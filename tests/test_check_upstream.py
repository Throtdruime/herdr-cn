import json
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.error
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO_ROOT / "scripts"))

import check_upstream  # noqa: E402

CHECK_UPSTREAM_SCRIPT = REPO_ROOT / "scripts" / "check_upstream.py"

SAMPLE_CODEX_RS = """\
#[strum(serialize_all = "kebab-case")]
pub enum SlashCommand {
    Compact,
    #[strum(to_string = "rc", serialize = "remote")]
    Rc,
    NewBrandCmd,
    // Debugging commands.
    #[strum(serialize = "debug-m-drop")]
    MemoryDrop,
}

impl SlashCommand {
    pub fn description(self) -> &'static str {
        match self {
            SlashCommand::Compact => "summarize conversation cleanly",
            SlashCommand::Rc => "enable remote control",
            SlashCommand::NewBrandCmd => "try a brand new codex command",
            SlashCommand::MemoryDrop => "debug drop",
        }
    }
}
"""

SAMPLE_CLAUDE_MD = """\
# Commands

## All commands

| Command | Purpose |
| :- | :- |
| `/compact [instructions]` | Free up context by summarizing the conversation so far |
| `/fresh-cmd [arg]` | Brand new claude command. Alias: `/fc` |
"""

SAMPLE_AGY_MD = """\
# Antigravity CLI Reference

## Slash commands

| Command | Description |
| --- | --- |
| `/help` | Open the help panel |
| `/brand-new` | A new agy slash command |
"""

SAMPLE_HERDR_RELEASE_JSON = json.dumps(
    {
        "tag_name": "v0.9.6",
        "html_url": "https://github.com/herdrdev/herdr/releases/tag/v0.9.6",
        "published_at": "2026-12-01T00:00:00Z",
    }
)


def _write_sample_dicts(root: Path) -> None:
    (root / "host.toml").write_text(
        """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-27"

[[entries]]
en = "spaces"
zh = "工作区列表栏"
""",
        encoding="utf-8",
    )
    (root / "codex.toml").write_text(
        """\
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex/blob/main/codex-rs/tui/src/slash_command.rs"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/compact"
en_desc_prefix = "old prefix that changed"
zh = "压缩对话上下文"

[[entries]]
en = "/rc"
en_desc_prefix = "enable remote control"
zh = "开启远程控制"

[[entries]]
en = "/removed-cmd"
en_desc_prefix = "no longer exists"
zh = "已移除旧命令"
""",
        encoding="utf-8",
    )
    (root / "claude.toml").write_text(
        """\
[meta]
kind = "agent"
target = "claude"
en_doc_url = "https://code.claude.com/docs/en/commands"
zh_doc_url = "https://code.claude.com/docs/zh-CN/commands"
verified_at = "2026-11-27"

[[entries]]
en = "/compact"
en_desc_prefix = "Free up context by summarizing"
zh = "压缩对话上下文"
""",
        encoding="utf-8",
    )
    (root / "agy.toml").write_text(
        """\
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "https://antigravity.google/docs/cli/reference"
verified_at = "2026-11-27"

[[entries]]
en = "/help"
en_desc_prefix = "Open the help panel"
zh = "打开帮助面板"
""",
        encoding="utf-8",
    )


class _QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:  # noqa: A002
        return


class TestCheckUpstream(unittest.TestCase):
    def test_inspect_all_four_sources_reports_new_removed_changed_and_release_update(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dicts_dir = Path(tmp) / "dicts"
            dicts_dir.mkdir()
            _write_sample_dicts(dicts_dir)

            responses = {
                check_upstream.DEFAULT_CODEX_URL: SAMPLE_CODEX_RS,
                check_upstream.DEFAULT_CLAUDE_URL: SAMPLE_CLAUDE_MD,
                check_upstream.DEFAULT_AGY_URL: SAMPLE_AGY_MD,
                check_upstream.DEFAULT_HERDR_RELEASE_URL: SAMPLE_HERDR_RELEASE_JSON,
                check_upstream.DEFAULT_HERDR_DOC_URL: "<html><body>herdr docs</body></html>",
            }

            def mock_fetch(url: str) -> str:
                if url not in responses:
                    raise KeyError(f"unexpected URL: {url}")
                return responses[url]

            results = check_upstream.inspect_all_sources(
                dicts_dir=dicts_dir,
                fetcher=mock_fetch,
                check_agy_locale=False,
            )
            by_source = {r.source: r for r in results}

            # herdr release update detected
            self.assertEqual(by_source["herdr"].status, "OK")
            self.assertEqual(by_source["herdr"].local_version, "v0.9.5")
            self.assertEqual(by_source["herdr"].upstream_version, "v0.9.6")
            self.assertTrue(by_source["herdr"].version_changed)

            # codex diff: /new-brand-cmd added, /removed-cmd missing upstream, /compact desc changed
            codex_res = by_source["codex"]
            self.assertEqual(codex_res.status, "OK")
            self.assertIn("/new-brand-cmd", codex_res.added_commands)
            self.assertNotIn("/debug-m-drop", codex_res.added_commands)
            self.assertIn("/removed-cmd", codex_res.removed_commands)
            self.assertIn("/compact", codex_res.changed_descriptions)

            # claude diff: /fresh-cmd added
            claude_res = by_source["claude"]
            self.assertEqual(claude_res.status, "OK")
            self.assertIn("/fresh-cmd", claude_res.added_commands)
            self.assertNotIn("/compact", claude_res.added_commands)

            # agy diff: /brand-new added
            agy_res = by_source["agy"]
            self.assertEqual(agy_res.status, "OK")
            self.assertIn("/brand-new", agy_res.added_commands)
            self.assertNotIn("/help", agy_res.added_commands)

            markdown = check_upstream.render_markdown_report(results)
            self.assertIn("v0.9.6", markdown)
            self.assertIn("/new-brand-cmd", markdown)
            self.assertIn("/fresh-cmd", markdown)
            self.assertIn("/brand-new", markdown)

    def test_single_site_rate_limit_or_timeout_skips_safely_without_crashing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dicts_dir = Path(tmp) / "dicts"
            dicts_dir.mkdir()
            _write_sample_dicts(dicts_dir)

            def flaky_fetch(url: str) -> str:
                if url == check_upstream.DEFAULT_CLAUDE_URL:
                    raise urllib.error.HTTPError(url, 429, "Too Many Requests", hdrs=None, fp=None)
                if url == check_upstream.DEFAULT_AGY_URL:
                    raise TimeoutError("timed out")
                if url == check_upstream.DEFAULT_CODEX_URL:
                    return SAMPLE_CODEX_RS
                if url == check_upstream.DEFAULT_HERDR_RELEASE_URL:
                    return SAMPLE_HERDR_RELEASE_JSON
                if url == check_upstream.DEFAULT_HERDR_DOC_URL:
                    return "<html><body>herdr docs</body></html>"
                raise KeyError(url)

            results = check_upstream.inspect_all_sources(
                dicts_dir=dicts_dir,
                fetcher=flaky_fetch,
                check_agy_locale=False,
            )
            by_source = {r.source: r for r in results}

            self.assertEqual(by_source["claude"].status, "SKIPPED")
            self.assertIn("429", by_source["claude"].skip_reason)
            self.assertEqual(by_source["agy"].status, "SKIPPED")
            self.assertIn("timed out", by_source["agy"].skip_reason)
            self.assertEqual(by_source["codex"].status, "OK")
            self.assertEqual(by_source["herdr"].status, "OK")

            markdown = check_upstream.render_markdown_report(results)
            self.assertIn("SKIPPED", markdown)
            self.assertIn("/new-brand-cmd", markdown)

    def test_cli_runs_against_local_http_and_writes_report_with_zero_exit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dicts_dir = root / "dicts"
            dicts_dir.mkdir()
            _write_sample_dicts(dicts_dir)

            web_dir = root / "web"
            web_dir.mkdir()
            (web_dir / "slash_command.rs").write_text(SAMPLE_CODEX_RS, encoding="utf-8")
            (web_dir / "commands.md").write_text(SAMPLE_CLAUDE_MD, encoding="utf-8")
            (web_dir / "reference.md").write_text(SAMPLE_AGY_MD, encoding="utf-8")
            (web_dir / "release.json").write_text(SAMPLE_HERDR_RELEASE_JSON, encoding="utf-8")
            (web_dir / "herdr-docs.html").write_text("<html>herdr docs</html>", encoding="utf-8")

            handler = partial(_QuietHandler, directory=str(web_dir))
            server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
            port = server.server_address[1]
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            report_path = root / "report.md"
            try:
                base = f"http://127.0.0.1:{port}"
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(CHECK_UPSTREAM_SCRIPT),
                        "--dicts-dir",
                        str(dicts_dir),
                        "--codex-url",
                        f"{base}/slash_command.rs",
                        "--claude-url",
                        f"{base}/commands.md",
                        "--agy-url",
                        f"{base}/reference.md",
                        "--herdr-release-url",
                        f"{base}/release.json",
                        "--herdr-doc-url",
                        f"{base}/herdr-docs.html",
                        "--skip-agy-locale",
                        "--output",
                        str(report_path),
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
            finally:
                server.shutdown()
                server.server_close()

            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertTrue(report_path.is_file())
            report_text = report_path.read_text(encoding="utf-8")
            self.assertIn("/new-brand-cmd", report_text)
            self.assertIn("/fresh-cmd", report_text)
            self.assertIn("/brand-new", report_text)
            self.assertIn("v0.9.6", report_text)


if __name__ == "__main__":
    unittest.main()
