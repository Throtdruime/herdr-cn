#!/usr/bin/env python3
"""Decoupled upstream dictionary entry inspector for herdr-cn.

Fetches machine-readable upstream sources for:
  - herdr: latest GitHub Release tag vs dicts/host.toml [meta].upstream_version
  - agy: https://antigravity.google/docs/cli/reference.md (+ optional Astro zh-CN locale probe)
  - claude: https://code.claude.com/docs/en/commands.md
  - codex: https://raw.githubusercontent.com/openai/codex/main/codex-rs/tui/src/slash_command.rs

Compares upstream entries against local dicts/*.toml and emits a Markdown diff
report. Any single-site network timeout, HTTP error, or rate limit is safely
recorded as SKIPPED without crashing or attempting anti-bot bypasses.
"""

from __future__ import annotations

import argparse
import datetime
import json
import re
import sys
import tomllib
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Literal

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import fetch_agy_locale  # noqa: E402

DEFAULT_HERDR_RELEASE_URL = "https://api.github.com/repos/herdrdev/herdr/releases/latest"
DEFAULT_HERDR_DOC_URL = "https://herdr.dev/docs/"
DEFAULT_AGY_URL = "https://antigravity.google/docs/cli/reference.md"
DEFAULT_AGY_PAGE_URL = "https://antigravity.google/docs/cli/reference"
DEFAULT_CLAUDE_URL = "https://code.claude.com/docs/en/commands.md"
DEFAULT_CODEX_URL = (
    "https://raw.githubusercontent.com/openai/codex/main/codex-rs/tui/src/slash_command.rs"
)

DEFAULT_TIMEOUT_SECS = 20
USER_AGENT = "herdr-cn-upstream-checker/1.0 (pure-python; no-browser)"
ALL_SOURCES = ("herdr", "agy", "claude", "codex")

CODEX_DEBUG_EXCLUDED = {"/debug-m-drop", "/debug-m-update", "/test-approval"}

MD_TABLE_ROW_RE = re.compile(r"^\|\s*(.+?)\s*\|\s*(.+?)\s*\|?\s*$")
BACKTICK_CMD_RE = re.compile(r"`(/[A-Za-z0-9][A-Za-z0-9_-]*)(?:\s[^`]*)?`")
STRUM_TO_STRING_RE = re.compile(r'to_string\s*=\s*"([^"]+)"')
STRUM_SERIALIZE_RE = re.compile(r'serialize\s*=\s*"([^"]+)"')
PASCAL_WORD_RE = re.compile(r"(?<!^)(?=[A-Z])")


@dataclass
class SourceReport:
    source: str
    url: str
    status: Literal["OK", "SKIPPED"]
    skip_reason: str = ""
    local_count: int = 0
    upstream_count: int = 0
    local_version: str = ""
    upstream_version: str = ""
    release_url: str = ""
    version_changed: bool = False
    added_commands: dict[str, str] = field(default_factory=dict)
    removed_commands: list[str] = field(default_factory=list)
    changed_descriptions: dict[str, tuple[str, str]] = field(default_factory=dict)
    notes: list[str] = field(default_factory=list)


def default_http_fetch(url: str, *, timeout: int = DEFAULT_TIMEOUT_SECS) -> str:
    headers = {
        "User-Agent": USER_AGENT,
        "Accept": "application/vnd.github+json, text/markdown, text/plain, */*;q=0.8",
    }
    req = urllib.request.Request(url, headers=headers)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        charset = resp.headers.get_content_charset() or "utf-8"
        return resp.read().decode(charset, errors="replace")


def _format_skip_reason(exc: BaseException) -> str:
    if isinstance(exc, urllib.error.HTTPError):
        return f"HTTP {exc.code} {exc.reason}"
    if isinstance(exc, urllib.error.URLError):
        return f"URL error: {exc.reason}"
    if isinstance(exc, TimeoutError):
        return f"timeout: {exc}"
    return f"{type(exc).__name__}: {exc}"


def _pascal_to_kebab(name: str) -> str:
    return PASCAL_WORD_RE.sub("-", name).lower()


def _load_dict_toml(path: Path) -> dict[str, Any]:
    with path.open("rb") as fh:
        return tomllib.load(fh)


def _dict_entries_map(data: dict[str, Any]) -> dict[str, str]:
    result: dict[str, str] = {}
    for entry in data.get("entries", []):
        en = entry.get("en")
        if isinstance(en, str) and en:
            prefix = entry.get("en_desc_prefix", "")
            result[en] = prefix if isinstance(prefix, str) else ""
    return result


def _strip_rust_line_comment(line: str) -> str:
    idx = line.find("//")
    return line[:idx] if idx != -1 else line


def _extract_braced_block(source: str, anchor: str) -> str:
    start = source.find(anchor)
    if start == -1:
        return ""
    brace_start = source.find("{", start)
    if brace_start == -1:
        return ""
    depth = 0
    in_string = False
    in_line_comment = False
    i = brace_start
    n = len(source)
    while i < n:
        ch = source[i]
        if in_line_comment:
            if ch == "\n":
                in_line_comment = False
            i += 1
            continue
        if in_string:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            in_line_comment = True
            i += 2
            continue
        if ch == '"':
            in_string = True
            i += 1
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[brace_start + 1 : i]
        i += 1
    return ""


def parse_codex_slash_commands(rust_source: str) -> dict[str, str]:
    """Parse SlashCommand enum variants and their descriptions from codex slash_command.rs."""
    enum_body = _extract_braced_block(rust_source, "pub enum SlashCommand")
    if not enum_body:
        raise ValueError("Could not find 'pub enum SlashCommand' in codex source")

    variant_to_cmd: dict[str, str] = {}
    pending_attrs: list[str] = []

    for raw_line in enum_body.splitlines():
        line = _strip_rust_line_comment(raw_line).strip()
        if not line:
            continue
        if line.startswith("#["):
            pending_attrs.append(line)
            continue
        m = re.match(r"^([A-Z][A-Za-z0-9_]*)\s*(?:,|$)", line)
        if not m:
            pending_attrs.clear()
            continue
        variant = m.group(1)
        attr_blob = " ".join(pending_attrs)
        pending_attrs.clear()

        to_str = STRUM_TO_STRING_RE.search(attr_blob)
        ser = STRUM_SERIALIZE_RE.search(attr_blob)
        if to_str:
            cmd_name = f"/{to_str.group(1)}"
        elif ser:
            cmd_name = f"/{ser.group(1)}"
        else:
            cmd_name = f"/{_pascal_to_kebab(variant)}"
        variant_to_cmd[variant] = cmd_name

    desc_block = _extract_braced_block(rust_source, "pub fn description(")
    variant_descs: dict[str, str] = {}
    if desc_block:
        arm_re = re.compile(
            r"((?:SlashCommand::[A-Z][A-Za-z0-9_]*\s*(?:\|\s*)?)+)=>\s*\"((?:[^\"\\]|\\.)*)\"",
            re.DOTALL,
        )
        for arm_match in arm_re.finditer(desc_block):
            variants_expr = arm_match.group(1)
            raw_desc = arm_match.group(2).replace('\\"', '"').replace("\\n", " ").strip()
            for var_name in re.findall(r"SlashCommand::([A-Z][A-Za-z0-9_]*)", variants_expr):
                variant_descs[var_name] = raw_desc

    commands: dict[str, str] = {}
    for variant, cmd in variant_to_cmd.items():
        if cmd in CODEX_DEBUG_EXCLUDED or cmd.startswith("/debug-"):
            continue
        commands[cmd] = variant_descs.get(variant, "")
    return commands


def _clean_markdown_desc(text: str) -> str:
    # Remove markdown links [label](url) -> label, strip bold/code markers
    cleaned = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    cleaned = cleaned.replace("**", "").replace("`", "")
    cleaned = re.sub(r"\s+", " ", cleaned).strip()
    return cleaned


def parse_markdown_command_table(markdown: str) -> dict[str, str]:
    """Parse `/command` rows from official markdown reference tables."""
    commands: dict[str, str] = {}
    for raw_line in markdown.splitlines():
        line = raw_line.strip()
        if not line.startswith("|"):
            continue
        m = MD_TABLE_ROW_RE.match(line)
        if not m:
            continue
        col1, col2 = m.group(1).strip(), m.group(2).strip()
        if set(col1.replace("-", "").replace(":", "").strip()) == set() and col1:
            continue
        cmds_in_col = BACKTICK_CMD_RE.findall(col1)
        if not cmds_in_col:
            continue
        desc = _clean_markdown_desc(col2)
        for cmd in cmds_in_col:
            if cmd not in commands:
                commands[cmd] = desc
    return commands


def _diff_agent_commands(
    source: str,
    url: str,
    local_entries: dict[str, str],
    upstream_commands: dict[str, str],
) -> SourceReport:
    report = SourceReport(
        source=source,
        url=url,
        status="OK",
        local_count=len(local_entries),
        upstream_count=len(upstream_commands),
    )

    for cmd, desc in sorted(upstream_commands.items()):
        if cmd not in local_entries:
            report.added_commands[cmd] = desc
        else:
            local_prefix = local_entries[cmd]
            if local_prefix and desc and not desc.lower().startswith(local_prefix.lower()):
                report.changed_descriptions[cmd] = (local_prefix, desc)

    for cmd in sorted(local_entries):
        if cmd not in upstream_commands:
            report.removed_commands.append(cmd)

    return report


def _inspect_agent_source(
    source: str,
    dict_filename: str,
    url: str,
    dicts_dir: Path,
    fetcher: Callable[[str], str],
    parser: Callable[[str], dict[str, str]],
) -> SourceReport:
    local_entries = _dict_entries_map(_load_dict_toml(dicts_dir / dict_filename))
    try:
        raw_text = fetcher(url)
        upstream_commands = parser(raw_text)
    except (urllib.error.URLError, TimeoutError, OSError, ValueError) as exc:
        return SourceReport(
            source=source,
            url=url,
            status="SKIPPED",
            skip_reason=_format_skip_reason(exc),
            local_count=len(local_entries),
        )
    return _diff_agent_commands(source, url, local_entries, upstream_commands)


def inspect_herdr(
    dicts_dir: Path,
    fetcher: Callable[[str], str],
    *,
    release_url: str = DEFAULT_HERDR_RELEASE_URL,
    doc_url: str | None = None,
) -> SourceReport:
    host_data = _load_dict_toml(dicts_dir / "host.toml")
    local_version = str(host_data.get("meta", {}).get("upstream_version", ""))
    local_count = len(host_data.get("entries", []))
    try:
        raw = fetcher(release_url)
        payload = json.loads(raw)
    except (urllib.error.URLError, TimeoutError, OSError, ValueError) as exc:
        return SourceReport(
            source="herdr",
            url=release_url,
            status="SKIPPED",
            skip_reason=_format_skip_reason(exc),
            local_count=local_count,
            local_version=local_version,
        )

    tag_name = str(payload.get("tag_name", "")).strip()
    html_url = str(payload.get("html_url", "")).strip()
    report = SourceReport(
        source="herdr",
        url=release_url,
        status="OK",
        local_count=local_count,
        local_version=local_version,
        upstream_version=tag_name,
        release_url=html_url,
        version_changed=bool(tag_name and local_version and tag_name != local_version),
    )
    if doc_url:
        try:
            doc_body = fetcher(doc_url)
            report.notes.append(f"herdr docs reachable ({len(doc_body)} bytes): {doc_url}")
        except (urllib.error.URLError, TimeoutError, OSError) as exc:
            report.notes.append(f"herdr docs probe skipped: {_format_skip_reason(exc)}")
    return report


def inspect_codex(
    dicts_dir: Path,
    fetcher: Callable[[str], str],
    *,
    codex_url: str = DEFAULT_CODEX_URL,
) -> SourceReport:
    return _inspect_agent_source(
        "codex", "codex.toml", codex_url, dicts_dir, fetcher, parse_codex_slash_commands
    )


def inspect_claude(
    dicts_dir: Path,
    fetcher: Callable[[str], str],
    *,
    claude_url: str = DEFAULT_CLAUDE_URL,
) -> SourceReport:
    return _inspect_agent_source(
        "claude", "claude.toml", claude_url, dicts_dir, fetcher, parse_markdown_command_table
    )


def inspect_agy(
    dicts_dir: Path,
    fetcher: Callable[[str], str],
    *,
    agy_url: str = DEFAULT_AGY_URL,
    agy_page_url: str = DEFAULT_AGY_PAGE_URL,
    check_agy_locale: bool = True,
) -> SourceReport:
    report = _inspect_agent_source(
        "agy", "agy.toml", agy_url, dicts_dir, fetcher, parse_markdown_command_table
    )
    if report.status != "OK":
        return report
    if check_agy_locale:
        try:
            locale_info = fetch_agy_locale.fetch_agy_locale(
                page_url=agy_page_url,
                locale="zh-CN",
                bundle="docs",
                fetcher=fetcher,
            )
            flat_count = len(fetch_agy_locale.extract_text_mappings(locale_info["data"]))
            report.notes.append(
                f"Astro zh-CN locale bundle reachable ({flat_count} strings): {locale_info['bundle_url']}"
            )
        except (
            fetch_agy_locale.LocaleExtractionError,
            urllib.error.URLError,
            TimeoutError,
            OSError,
        ) as exc:
            report.notes.append(f"Astro zh-CN locale probe skipped: {_format_skip_reason(exc)}")
    return report


def inspect_all_sources(
    *,
    dicts_dir: Path,
    fetcher: Callable[[str], str] | None = None,
    sources: tuple[str, ...] = ALL_SOURCES,
    herdr_release_url: str = DEFAULT_HERDR_RELEASE_URL,
    herdr_doc_url: str | None = DEFAULT_HERDR_DOC_URL,
    agy_url: str = DEFAULT_AGY_URL,
    agy_page_url: str = DEFAULT_AGY_PAGE_URL,
    claude_url: str = DEFAULT_CLAUDE_URL,
    codex_url: str = DEFAULT_CODEX_URL,
    check_agy_locale: bool = True,
    timeout: int = DEFAULT_TIMEOUT_SECS,
) -> list[SourceReport]:
    active_fetcher = fetcher or (lambda url: default_http_fetch(url, timeout=timeout))
    results: list[SourceReport] = []
    for src in sources:
        if src == "herdr":
            results.append(
                inspect_herdr(
                    dicts_dir,
                    active_fetcher,
                    release_url=herdr_release_url,
                    doc_url=herdr_doc_url,
                )
            )
        elif src == "agy":
            results.append(
                inspect_agy(
                    dicts_dir,
                    active_fetcher,
                    agy_url=agy_url,
                    agy_page_url=agy_page_url,
                    check_agy_locale=check_agy_locale,
                )
            )
        elif src == "claude":
            results.append(inspect_claude(dicts_dir, active_fetcher, claude_url=claude_url))
        elif src == "codex":
            results.append(inspect_codex(dicts_dir, active_fetcher, codex_url=codex_url))
    return results


def render_markdown_report(results: list[SourceReport]) -> str:
    today = datetime.date.today().isoformat()
    lines: list[str] = [
        f"# Upstream Dictionary Inspection Report ({today})",
        "",
        "| Source | Status | Summary |",
        "| :--- | :--- | :--- |",
    ]
    for r in results:
        if r.status == "SKIPPED":
            summary = f"Skipped safely ({r.skip_reason})"
        elif r.source == "herdr":
            if r.version_changed:
                summary = f"Update available: local `{r.local_version}` -> upstream `{r.upstream_version}`"
            else:
                summary = f"Up to date (`{r.local_version}`, {r.local_count} host entries)"
        else:
            summary = (
                f"local {r.local_count} / upstream {r.upstream_count}; "
                f"+{len(r.added_commands)} added, -{len(r.removed_commands)} missing, "
                f"~{len(r.changed_descriptions)} desc changed"
            )
        lines.append(f"| `{r.source}` | **{r.status}** | {summary} |")

    lines.append("")

    for r in results:
        lines.append(f"## {r.source}")
        lines.append(f"- Source URL: `{r.url}`")
        if r.status == "SKIPPED":
            lines.append(f"- Status: **SKIPPED** ({r.skip_reason})")
            lines.append("")
            continue

        if r.source == "herdr":
            lines.append(f"- Local `upstream_version`: `{r.local_version}`")
            lines.append(f"- Latest Upstream Release: `{r.upstream_version or 'unknown'}`")
            if r.release_url:
                lines.append(f"- Release URL: {r.release_url}")
            if r.version_changed:
                lines.append(
                    f"- Action: run `python3 scripts/inject_upstream.py --upstream-dir <herdr-{r.upstream_version}> --dicts-dir dicts --check-only` to check for Drift."
                )
            for note in r.notes:
                lines.append(f"- Note: {note}")
            lines.append("")
            continue

        lines.append(f"- Local entries: {r.local_count} | Upstream commands: {r.upstream_count}")
        if r.added_commands:
            lines.append("- **New upstream commands not yet in dictionary**:")
            for cmd, desc in r.added_commands.items():
                short_desc = desc[:120] + ("..." if len(desc) > 120 else "")
                lines.append(f"  - `{cmd}` — {short_desc or '(no description)'}")
        if r.removed_commands:
            lines.append("- **Dictionary commands not found in upstream source**:")
            for cmd in r.removed_commands:
                lines.append(f"  - `{cmd}`")
        if r.changed_descriptions:
            lines.append("- **Changed `en_desc_prefix` candidates**:")
            for cmd, (old_prefix, new_desc) in r.changed_descriptions.items():
                short_new = new_desc[:100] + ("..." if len(new_desc) > 100 else "")
                lines.append(f"  - `{cmd}`: local prefix `{old_prefix}` vs upstream `{short_new}`")
        if not r.added_commands and not r.removed_commands and not r.changed_descriptions:
            lines.append("- No differences detected.")
        for note in r.notes:
            lines.append(f"- Note: {note}")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Inspect upstream herdr/agy/claude/codex sources and diff against local dicts/*.toml."
    )
    parser.add_argument(
        "--dicts-dir",
        type=Path,
        default=Path("dicts"),
        help="Path to local dictionary directory (default: dicts)",
    )
    parser.add_argument(
        "--sources",
        default=",".join(ALL_SOURCES),
        help="Comma-separated subset of sources to inspect (default: herdr,agy,claude,codex)",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Optional path to write the Markdown report",
    )
    parser.add_argument(
        "--timeout",
        type=int,
        default=DEFAULT_TIMEOUT_SECS,
        help=f"HTTP timeout per request in seconds (default: {DEFAULT_TIMEOUT_SECS})",
    )
    parser.add_argument("--herdr-release-url", default=DEFAULT_HERDR_RELEASE_URL)
    parser.add_argument("--herdr-doc-url", default=DEFAULT_HERDR_DOC_URL)
    parser.add_argument("--agy-url", default=DEFAULT_AGY_URL)
    parser.add_argument("--agy-page-url", default=DEFAULT_AGY_PAGE_URL)
    parser.add_argument("--claude-url", default=DEFAULT_CLAUDE_URL)
    parser.add_argument("--codex-url", default=DEFAULT_CODEX_URL)
    parser.add_argument(
        "--skip-agy-locale",
        action="store_true",
        help="Skip probing Antigravity Astro zh-CN locale bundle",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if not args.dicts_dir.is_dir():
        print(f"error: dicts directory does not exist: {args.dicts_dir}", file=sys.stderr)
        return 2

    requested = tuple(s.strip() for s in args.sources.split(",") if s.strip())
    unknown = [s for s in requested if s not in ALL_SOURCES]
    if unknown:
        print(
            f"error: unknown source(s): {', '.join(unknown)} (valid: {', '.join(ALL_SOURCES)})",
            file=sys.stderr,
        )
        return 2

    results = inspect_all_sources(
        dicts_dir=args.dicts_dir,
        sources=requested,
        herdr_release_url=args.herdr_release_url,
        herdr_doc_url=args.herdr_doc_url,
        agy_url=args.agy_url,
        agy_page_url=args.agy_page_url,
        claude_url=args.claude_url,
        codex_url=args.codex_url,
        check_agy_locale=not args.skip_agy_locale,
        timeout=args.timeout,
    )
    markdown = render_markdown_report(results)
    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(markdown, encoding="utf-8")
    sys.stdout.write(markdown)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
