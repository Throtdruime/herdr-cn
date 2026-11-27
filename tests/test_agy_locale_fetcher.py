import json
import subprocess
import sys
import tempfile
import threading
import unittest
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO_ROOT / "scripts"))

import fetch_agy_locale  # noqa: E402

FETCHER_SCRIPT = REPO_ROOT / "scripts" / "fetch_agy_locale.py"

SAMPLE_HTML = """\
<!doctype html>
<html>
<head>
  <script type="module" src="/_astro/SharedHeadBootstrap.astro_astro_type_script_index_0_lang.abc123.js"></script>
  <script type="module" src="/_astro/LanguageSelector.astro_astro_type_script_index_0_lang.BIGLmtMY.js"></script>
</head>
<body><h1>CLI commands</h1></body>
</html>
"""

SAMPLE_LANG_SELECTOR_JS = 'import"./runtime.B6lFiCHr.js";'

SAMPLE_RUNTIME_JS = """\
var ct=Object.assign({
"../locales/ja/docs.json":()=>H(()=>import(`./docs.6W8Yemfy.js`),[]),
"../locales/zh-CN/docs.json":()=>H(()=>import(`./docs.s8KAMXXf.js`),[]),
"../locales/zh-CN/ui.json":()=>H(()=>import(`./ui.DcGzXAj_.js`).then(e=>e.n),__vite__mapDeps([16,1]))
});
"""

# Mirrors Astro/Vite bundle output with backtick and single-quoted JSON.parse literals
SAMPLE_DOCS_ZH_CN_JS = (
    r'var e=JSON.parse(`{"cli/reference":{"title":"CLI 参考","headings":{"core-slash-commands":"核心斜杠命令"}}}`),'
    r't=JSON.parse(`{"Add a directory path to the active workspace.":"将目录路径添加到当前工作区。","Use \`/compact\` to free context.":"使用 \`/compact\` 释放上下文。","Line1\\nLine2":"第一行\\n第二行"}`),'
    r"n=JSON.parse('{\"Ask a side question\":\"提出旁路问题\",\"It\'s ready\":\"已就绪\"}'),"
    r'r={pages:e,globalTextMap:t,promptExamples:n};'
    r'export{r as default,t as globalTextMap,e as pages,n as promptExamples};'
)


class _QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:  # noqa: A002
        return


SAMPLE_RESPONSES = {
    "https://antigravity.google/docs/cli/reference": SAMPLE_HTML,
    "https://antigravity.google/_astro/LanguageSelector.astro_astro_type_script_index_0_lang.BIGLmtMY.js": SAMPLE_LANG_SELECTOR_JS,
    "https://antigravity.google/_astro/runtime.B6lFiCHr.js": SAMPLE_RUNTIME_JS,
    "https://antigravity.google/_astro/docs.s8KAMXXf.js": SAMPLE_DOCS_ZH_CN_JS,
}


class TestAgyLocaleFetcher(unittest.TestCase):
    def test_fetch_agy_locale_resolves_astro_chain_and_parses_all_sections(self) -> None:
        def mock_fetch(url: str) -> str:
            if url not in SAMPLE_RESPONSES:
                raise KeyError(f"unexpected URL: {url}")
            return SAMPLE_RESPONSES[url]

        result = fetch_agy_locale.fetch_agy_locale(
            page_url="https://antigravity.google/docs/cli/reference",
            locale="zh-CN",
            bundle="docs",
            fetcher=mock_fetch,
        )

        self.assertEqual(result["locale"], "zh-CN")
        self.assertEqual(result["bundle"], "docs")
        self.assertEqual(
            result["bundle_url"],
            "https://antigravity.google/_astro/docs.s8KAMXXf.js",
        )
        data = result["data"]
        self.assertEqual(data["pages"]["cli/reference"]["title"], "CLI 参考")
        self.assertEqual(
            data["globalTextMap"]["Add a directory path to the active workspace."],
            "将目录路径添加到当前工作区。",
        )
        self.assertEqual(
            data["globalTextMap"]["Use `/compact` to free context."],
            "使用 `/compact` 释放上下文。",
        )
        self.assertEqual(data["promptExamples"]["It's ready"], "已就绪")

        flat = fetch_agy_locale.extract_text_mappings(data)
        self.assertEqual(
            flat["Add a directory path to the active workspace."],
            "将目录路径添加到当前工作区。",
        )
        self.assertEqual(flat["Ask a side question"], "提出旁路问题")

    def test_missing_locale_raises_clear_error(self) -> None:
        with self.assertRaises(fetch_agy_locale.LocaleExtractionError) as ctx:
            fetch_agy_locale.fetch_agy_locale(
                page_url="https://antigravity.google/docs/cli/reference",
                locale="xx-YY",
                bundle="docs",
                fetcher=lambda u: SAMPLE_RESPONSES[u],
            )
        self.assertIn("xx-YY", str(ctx.exception))

    def test_cli_extracts_flat_json_and_query_over_local_http(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docs" / "cli").mkdir(parents=True)
            (root / "_astro").mkdir(parents=True)
            (root / "docs" / "cli" / "reference").write_text(SAMPLE_HTML, encoding="utf-8")
            (
                root
                / "_astro"
                / "LanguageSelector.astro_astro_type_script_index_0_lang.BIGLmtMY.js"
            ).write_text(SAMPLE_LANG_SELECTOR_JS, encoding="utf-8")
            (root / "_astro" / "runtime.B6lFiCHr.js").write_text(
                SAMPLE_RUNTIME_JS, encoding="utf-8"
            )
            (root / "_astro" / "docs.s8KAMXXf.js").write_text(
                SAMPLE_DOCS_ZH_CN_JS, encoding="utf-8"
            )

            handler = partial(_QuietHandler, directory=str(root))
            server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
            port = server.server_address[1]
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                out_file = root / "zh-cn-flat.json"
                url = f"http://127.0.0.1:{port}/docs/cli/reference"
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(FETCHER_SCRIPT),
                        "--url",
                        url,
                        "--flat",
                        "--output",
                        str(out_file),
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, msg=proc.stderr)
                parsed = json.loads(out_file.read_text(encoding="utf-8"))
                self.assertEqual(
                    parsed["Add a directory path to the active workspace."],
                    "将目录路径添加到当前工作区。",
                )

                query_proc = subprocess.run(
                    [
                        sys.executable,
                        str(FETCHER_SCRIPT),
                        "--url",
                        url,
                        "--query",
                        "compact",
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(query_proc.returncode, 0, msg=query_proc.stderr)
                self.assertIn("释放上下文", query_proc.stdout)
            finally:
                server.shutdown()
                server.server_close()


if __name__ == "__main__":
    unittest.main()
