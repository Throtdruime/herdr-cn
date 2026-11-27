#!/usr/bin/env python3
"""Pure-terminal fetcher and parser for Antigravity (agy) static Astro locale bundles.

Works in headless WSL2 / Linux terminals with zero browser or Node.js dependencies.
Resolves:
  docs page HTML -> /_astro/LanguageSelector*.js -> ./runtime.<hash>.js
  -> ../locales/<locale>/<bundle>.json -> ./<bundle>.<hash>.js -> parsed JSON data.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Callable
from urllib.parse import urljoin

DEFAULT_PAGE_URL = "https://antigravity.google/docs/cli/reference"
DEFAULT_LOCALE = "zh-CN"
DEFAULT_BUNDLE = "docs"
DEFAULT_TIMEOUT_SECS = 20
USER_AGENT = "herdr-cn-locale-fetcher/1.0 (pure-python; no-browser)"

ASTRO_SCRIPT_RE = re.compile(r"""(?:src|href)\s*=\s*["']([^"']*/_astro/[^"']+\.js)["']""")
RUNTIME_IMPORT_RE = re.compile(r"""["'`]((?:\./|/_astro/)?runtime\.[A-Za-z0-9_-]+\.js)["'`]""")
JSON_PARSE_VAR_RE = re.compile(r"""\b([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*JSON\.parse\s*\(""")
EXPORT_BLOCK_RE = re.compile(r"""export\s*\{([^}]+)\}""")


class LocaleExtractionError(RuntimeError):
    """Raised when the Astro locale script chain or bundle payload cannot be parsed."""


def default_http_fetch(url: str, *, timeout: int = DEFAULT_TIMEOUT_SECS) -> str:
    req = urllib.request.Request(
        url,
        headers={
            "User-Agent": USER_AGENT,
            "Accept": "text/html,application/javascript,application/json,*/*;q=0.8",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            charset = resp.headers.get_content_charset() or "utf-8"
            return resp.read().decode(charset, errors="replace")
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise LocaleExtractionError(f"Failed to fetch {url}: {exc}") from exc


def _extract_astro_script_urls(html: str, page_url: str) -> list[str]:
    seen: set[str] = set()
    urls: list[str] = []
    for match in ASTRO_SCRIPT_RE.finditer(html):
        resolved = urljoin(page_url, match.group(1))
        if resolved not in seen:
            seen.add(resolved)
            urls.append(resolved)
    # Prioritize LanguageSelector and SharedHeadBootstrap scripts first.
    urls.sort(
        key=lambda u: (
            0 if "LanguageSelector" in u else 1 if "runtime." in u else 2 if "SharedHeadBootstrap" in u else 3,
            u,
        )
    )
    return urls


def discover_runtime_script_url(
    html: str,
    page_url: str,
    fetcher: Callable[[str], str],
) -> str:
    direct = RUNTIME_IMPORT_RE.search(html)
    if direct:
        return urljoin(page_url, direct.group(1))

    candidates = _extract_astro_script_urls(html, page_url)
    for script_url in candidates:
        if "/runtime." in script_url:
            return script_url
        script_body = fetcher(script_url)
        match = RUNTIME_IMPORT_RE.search(script_body)
        if match:
            return urljoin(script_url, match.group(1))

    raise LocaleExtractionError(
        f"Could not discover Astro runtime script from {page_url} "
        f"(checked {len(candidates)} /_astro/*.js references)"
    )


def discover_locale_bundle_url(
    runtime_js: str,
    runtime_url: str,
    *,
    locale: str = DEFAULT_LOCALE,
    bundle: str = DEFAULT_BUNDLE,
) -> str:
    target_key = f"../locales/{locale}/{bundle}.json"
    escaped_key = re.escape(target_key)
    pattern = re.compile(
        rf"""["'`]{escaped_key}["'`]\s*:\s*[^}}]*?import\(\s*["'`]([^"'`]+\.js)["'`]\s*\)"""
    )
    match = pattern.search(runtime_js)
    if not match:
        available = sorted(
            set(re.findall(r"""\.\./locales/([A-Za-z0-9_-]+)/([A-Za-z0-9_-]+)\.json""", runtime_js))
        )
        available_hint = ", ".join(f"{loc}/{bnd}" for loc, bnd in available[:12])
        raise LocaleExtractionError(
            f"Locale bundle '{locale}/{bundle}' not found in {runtime_url}. "
            f"Sample available entries: {available_hint or 'none'}"
        )
    return urljoin(runtime_url, match.group(1))


def _decode_js_string_literal(source: str, start_idx: int) -> tuple[str, int]:
    """Decode a JavaScript string literal starting at start_idx (', \", or `)."""
    quote = source[start_idx]
    if quote not in ("`", "'", '"'):
        raise LocaleExtractionError(f"Expected JS string quote at offset {start_idx}, got {quote!r}")

    out: list[str] = []
    i = start_idx + 1
    n = len(source)
    simple_escapes = {
        "n": "\n",
        "r": "\r",
        "t": "\t",
        "b": "\b",
        "f": "\f",
        "v": "\v",
        "0": "\0",
        "\\": "\\",
        "'": "'",
        '"': '"',
        "`": "`",
        "$": "$",
    }

    while i < n:
        ch = source[i]
        if ch == quote:
            return "".join(out), i + 1
        if ch == "\\":
            i += 1
            if i >= n:
                raise LocaleExtractionError("Unterminated escape sequence in JS string literal")
            esc = source[i]
            if esc in simple_escapes:
                out.append(simple_escapes[esc])
                i += 1
            elif esc == "\n":
                i += 1
            elif esc == "\r":
                i += 2 if (i + 1 < n and source[i + 1] == "\n") else 1
            elif esc == "x" and i + 2 < n:
                out.append(chr(int(source[i + 1 : i + 3], 16)))
                i += 3
            elif esc == "u":
                if i + 1 < n and source[i + 1] == "{":
                    end_brace = source.find("}", i + 2)
                    if end_brace == -1:
                        raise LocaleExtractionError("Unterminated \\u{...} escape in JS string literal")
                    out.append(chr(int(source[i + 2 : end_brace], 16)))
                    i = end_brace + 1
                elif i + 4 < n:
                    out.append(chr(int(source[i + 1 : i + 5], 16)))
                    i += 5
                else:
                    raise LocaleExtractionError("Truncated \\u escape in JS string literal")
            else:
                out.append(esc)
                i += 1
        else:
            out.append(ch)
            i += 1

    raise LocaleExtractionError(f"Unterminated JS string literal starting at offset {start_idx}")


def parse_astro_locale_bundle(js_source: str) -> dict[str, Any]:
    """Parse an Astro/Vite static locale JS bundle into a Python dict."""
    parsed_vars: dict[str, Any] = {}
    for match in JSON_PARSE_VAR_RE.finditer(js_source):
        var_name = match.group(1)
        pos = match.end()
        while pos < len(js_source) and js_source[pos].isspace():
            pos += 1
        if pos >= len(js_source) or js_source[pos] not in ("`", "'", '"'):
            continue
        raw_json, _ = _decode_js_string_literal(js_source, pos)
        try:
            parsed_vars[var_name] = json.loads(raw_json)
        except json.JSONDecodeError as exc:
            raise LocaleExtractionError(
                f"Failed to decode JSON payload for JS variable '{var_name}': {exc}"
            ) from exc

    if not parsed_vars:
        raise LocaleExtractionError("No JSON.parse(...) locale payloads found in JS bundle")

    # Map minified variable names to exported semantic names when available.
    named_exports: dict[str, Any] = {}
    for exp_match in EXPORT_BLOCK_RE.finditer(js_source):
        for item in exp_match.group(1).split(","):
            parts = [p.strip() for p in item.strip().split(" as ")]
            if len(parts) == 2:
                local_name, export_name = parts
            elif len(parts) == 1 and parts[0]:
                local_name = export_name = parts[0]
            else:
                continue
            if export_name != "default" and local_name in parsed_vars:
                named_exports[export_name] = parsed_vars[local_name]

    if named_exports:
        return named_exports
    return parsed_vars


def extract_text_mappings(bundle_data: dict[str, Any]) -> dict[str, str]:
    """Flatten nested Astro locale sections into a single EN -> ZH string mapping."""
    flat: dict[str, str] = {}

    def walk(node: Any) -> None:
        if not isinstance(node, dict):
            return
        for key, value in node.items():
            if key in {"_locale", "_meta", "locale", "slug", "id", "version"}:
                continue
            if isinstance(value, str):
                cleaned_key = key.strip()
                cleaned_val = value.strip()
                if cleaned_key and cleaned_val and cleaned_key != cleaned_val:
                    flat.setdefault(cleaned_key, cleaned_val)
            elif isinstance(value, dict):
                walk(value)

    # Prefer globalTextMap and textMap first, then pages/promptExamples/rest.
    for priority_key in ("globalTextMap", "textMap", "sidebarLabels", "subnavLabels", "promptExamples"):
        if priority_key in bundle_data:
            walk(bundle_data[priority_key])
    walk(bundle_data)
    return flat


def fetch_agy_locale(
    page_url: str = DEFAULT_PAGE_URL,
    locale: str = DEFAULT_LOCALE,
    bundle: str = DEFAULT_BUNDLE,
    *,
    fetcher: Callable[[str], str] | None = None,
) -> dict[str, Any]:
    fetch = fetcher or default_http_fetch
    html = fetch(page_url)
    runtime_url = discover_runtime_script_url(html, page_url, fetch)
    runtime_js = fetch(runtime_url)
    bundle_url = discover_locale_bundle_url(runtime_js, runtime_url, locale=locale, bundle=bundle)
    bundle_js = fetch(bundle_url)
    data = parse_astro_locale_bundle(bundle_js)
    return {
        "page_url": page_url,
        "runtime_url": runtime_url,
        "bundle_url": bundle_url,
        "locale": locale,
        "bundle": bundle,
        "data": data,
    }


def _build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Fetch and parse Antigravity (agy) static Astro locale bundles without a browser."
    )
    parser.add_argument("--url", default=DEFAULT_PAGE_URL, help=f"Docs page URL (default: {DEFAULT_PAGE_URL})")
    parser.add_argument("--locale", default=DEFAULT_LOCALE, help=f"Locale code (default: {DEFAULT_LOCALE})")
    parser.add_argument("--bundle", default=DEFAULT_BUNDLE, help=f"Bundle name (default: {DEFAULT_BUNDLE})")
    parser.add_argument(
        "--flat",
        action="store_true",
        help="Emit a flat EN -> ZH JSON mapping instead of the structured bundle payload.",
    )
    parser.add_argument(
        "--query",
        default=None,
        help="Filter flat EN -> ZH pairs by case-insensitive substring match and print JSON.",
    )
    parser.add_argument("-o", "--output", type=Path, default=None, help="Write JSON output to file.")
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = _build_arg_parser()
    args = parser.parse_args(argv)

    try:
        result = fetch_agy_locale(
            page_url=args.url,
            locale=args.locale,
            bundle=args.bundle,
        )
    except LocaleExtractionError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    if args.query is not None:
        flat = extract_text_mappings(result["data"])
        needle = args.query.lower()
        payload: Any = {
            k: v for k, v in flat.items() if needle in k.lower() or needle in v.lower()
        }
    elif args.flat:
        payload = extract_text_mappings(result["data"])
    else:
        payload = result

    rendered = json.dumps(payload, ensure_ascii=False, indent=2) + "\n"
    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8")
    else:
        sys.stdout.write(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
