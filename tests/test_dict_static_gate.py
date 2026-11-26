import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
GATE_SCRIPT = REPO_ROOT / "scripts" / "check_dicts.py"


def run_gate(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(GATE_SCRIPT), *args],
        capture_output=True,
        text=True,
        check=False,
    )


VALID_HOST_DICT = """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Blocked"
zh = "等待人工确认"
detail = "Agent 已暂停，正在等待权限审批或问题回复"
usage = "prefix+o 跳转处理"

[[entries]]
en = "New Worktree"
zh = "新建 Git Worktree"
detail = "基于新分支创建独立工作目录，便于多任务并行开发"
usage = "prefix+shift+g"
"""

VALID_AGENT_DICT = """\
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "https://antigravity.google/docs/cli/"
verified_at = "2026-11-26"

[[entries]]
en = "/add-dir"
en_desc_prefix = "Add a directory to the workspace"
zh = "向工作区添加目录"
detail = "允许当前会话读写项目目录之外的指定文件夹"
usage = "/add-dir <路径>"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩对话上下文"
detail = "将早期对话归纳为摘要以释放上下文空间，保留关键信息"
usage = "/compact [保留重点]"

[[entries]]
en = "/exit"
en_desc_prefix = "Exit the CLI"
zh = "退出当前程序"
detail = ""
usage = "/exit"
"""


class TestDictStaticGate(unittest.TestCase):
    def test_valid_host_and_agent_dictionaries_pass_with_zero_exit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            host_path = Path(tmp) / "host.toml"
            agent_path = Path(tmp) / "agy.toml"
            host_path.write_text(VALID_HOST_DICT, encoding="utf-8")
            agent_path.write_text(VALID_AGENT_DICT, encoding="utf-8")

            result = run_gate(str(host_path), str(agent_path))

            self.assertEqual(
                result.returncode,
                0,
                msg=f"expected exit 0, got {result.returncode}\nstdout: {result.stdout}\nstderr: {result.stderr}",
            )

    def test_missing_or_invalid_header_metadata_fails_with_diagnostics(self) -> None:
        cases = [
            (
                "missing_en_doc_url",
                """\
[meta]
kind = "agent"
target = "codex"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/exit"
zh = "退出当前程序"
""",
                "en_doc_url",
            ),
            (
                "invalid_zh_doc_url",
                """\
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex"
zh_doc_url = "not-a-url"
verified_at = "2026-11-26"

[[entries]]
en = "/exit"
zh = "退出当前程序"
""",
                "zh_doc_url",
            ),
            (
                "invalid_verified_at",
                """\
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex"
zh_doc_url = "none"
verified_at = "2026/11/26"

[[entries]]
en = "/exit"
zh = "退出当前程序"
""",
                "verified_at",
            ),
            (
                "host_missing_upstream_version",
                """\
[meta]
kind = "host"
target = "herdr"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Blocked"
zh = "等待人工确认"
""",
                "upstream_version",
            ),
            (
                "invalid_kind",
                """\
[meta]
kind = "plugin"
target = "foo"
en_doc_url = "https://example.com/en"
zh_doc_url = "https://example.com/zh"
verified_at = "2026-11-26"

[[entries]]
en = "/foo"
zh = "测试插件命令"
""",
                "kind",
            ),
            (
                "malformed_toml",
                """\
[meta
kind = "host"
""",
                "TOML",
            ),
        ]

        with tempfile.TemporaryDirectory() as tmp:
            for name, content, expected_hint in cases:
                with self.subTest(case=name):
                    path = Path(tmp) / f"{name}.toml"
                    path.write_text(content, encoding="utf-8")
                    result = run_gate(str(path))
                    combined = result.stdout + result.stderr
                    self.assertNotEqual(result.returncode, 0, msg=f"{name} should fail")
                    self.assertIn(path.name, combined)
                    self.assertIn(expected_hint, combined)

    def test_agent_dictionary_allows_none_zh_doc_url(self) -> None:
        content = """\
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/exit"
zh = "退出当前程序"
"""
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "codex.toml"
            path.write_text(content, encoding="utf-8")
            result = run_gate(str(path))
            self.assertEqual(result.returncode, 0, msg=result.stdout + result.stderr)

    def test_missing_required_fields_and_duplicate_trigger_keys_fail(self) -> None:
        cases = [
            (
                "missing_entries",
                """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"
""",
                "entries",
            ),
            (
                "missing_zh",
                """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Blocked"
""",
                "zh",
            ),
            (
                "missing_en",
                """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
zh = "等待人工确认"
""",
                "en",
            ),
            (
                "duplicate_trigger_key",
                """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Blocked"
zh = "等待人工确认"

[[entries]]
en = "Blocked"
zh = "等待用户回复"
""",
                "Blocked",
            ),
        ]

        with tempfile.TemporaryDirectory() as tmp:
            for name, content, expected_hint in cases:
                with self.subTest(case=name):
                    path = Path(tmp) / f"{name}.toml"
                    path.write_text(content, encoding="utf-8")
                    result = run_gate(str(path))
                    combined = result.stdout + result.stderr
                    self.assertNotEqual(result.returncode, 0, msg=f"{name} should fail")
                    self.assertIn(path.name, combined)
                    self.assertIn(expected_hint, combined)

    def test_invalid_slash_command_format_in_agent_dictionary_fails(self) -> None:
        bad_commands = [
            "compact",
            "/",
            "/model/config",
            "/add dir",
            " /exit",
            "/exit ",
        ]
        with tempfile.TemporaryDirectory() as tmp:
            for idx, bad_cmd in enumerate(bad_commands):
                with self.subTest(en=bad_cmd):
                    content = f"""\
[meta]
kind = "agent"
target = "claude"
en_doc_url = "https://code.claude.com/docs/en/"
zh_doc_url = "https://code.claude.com/docs/zh-CN/"
verified_at = "2026-11-26"

[[entries]]
en = {bad_cmd!r}
zh = "测试非法命令"
"""
                    path = Path(tmp) / f"bad_slash_{idx}.toml"
                    path.write_text(content, encoding="utf-8")
                    result = run_gate(str(path))
                    combined = result.stdout + result.stderr
                    self.assertNotEqual(result.returncode, 0, msg=f"{bad_cmd!r} should fail")
                    self.assertIn(path.name, combined)
                    self.assertIn(bad_cmd, combined)

    def test_single_line_width_and_style_constraints_fail(self) -> None:
        cases = [
            (
                "zh_too_short",
                'en = "/exit"\nzh = "退出"',
                "zh",
            ),
            (
                "zh_too_long",
                'en = "/compact"\nzh = "把早期对话全部压缩成摘要释放上下文"',
                "zh",
            ),
            (
                "zh_without_chinese",
                'en = "Worktree"\nzh = "Git Worktree"',
                "zh",
            ),
            (
                "zh_trailing_period",
                'en = "/exit"\nzh = "退出当前程序。"',
                "zh",
            ),
            (
                "detail_too_short",
                'en = "/compact"\nzh = "压缩对话上下文"\ndetail = "释放上下文空间"',
                "detail",
            ),
            (
                "detail_too_long",
                'en = "/compact"\nzh = "压缩对话上下文"\ndetail = "将早期对话内容全部归纳整理为结构化摘要以释放宝贵的模型上下文空间并保留全部关键决策"',
                "detail",
            ),
            (
                "usage_exceeds_25_cols",
                'en = "/add-dir"\nzh = "向工作区添加目录"\nusage = "/add-dir <超长路径参数说明超过限制>"',
                "usage",
            ),
            (
                "multiline_detail",
                'en = "/compact"\nzh = "压缩对话上下文"\ndetail = """将早期对话归纳为摘要\n释放上下文空间并保留关键信息"""',
                "detail",
            ),
        ]

        with tempfile.TemporaryDirectory() as tmp:
            for name, entry_body, expected_field in cases:
                with self.subTest(case=name):
                    kind = "host" if name == "zh_without_chinese" else "agent"
                    target = "herdr" if kind == "host" else "agy"
                    version_line = 'upstream_version = "v0.9.5"\n' if kind == "host" else ""
                    content = (
                        "[meta]\n"
                        f'kind = "{kind}"\n'
                        f'target = "{target}"\n'
                        f"{version_line}"
                        'en_doc_url = "https://example.com/en"\n'
                        'zh_doc_url = "https://example.com/zh"\n'
                        'verified_at = "2026-11-26"\n\n'
                        "[[entries]]\n"
                        f"{entry_body}\n"
                    )
                    path = Path(tmp) / f"{name}.toml"
                    path.write_text(content, encoding="utf-8")
                    result = run_gate(str(path))
                    combined = result.stdout + result.stderr
                    self.assertNotEqual(result.returncode, 0, msg=f"{name} should fail")
                    self.assertIn(path.name, combined)
                    self.assertIn(expected_field, combined)

    def test_directory_scanning_and_missing_targets(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            valid_dir = root / "valid"
            valid_dir.mkdir()
            (valid_dir / "host.toml").write_text(VALID_HOST_DICT, encoding="utf-8")
            (valid_dir / "agy.toml").write_text(VALID_AGENT_DICT, encoding="utf-8")
            ok = run_gate(str(valid_dir))
            self.assertEqual(ok.returncode, 0, msg=ok.stdout + ok.stderr)

            empty_dir = root / "empty"
            empty_dir.mkdir()
            empty_res = run_gate(str(empty_dir))
            self.assertNotEqual(empty_res.returncode, 0)
            self.assertIn("empty", empty_res.stdout + empty_res.stderr)

            missing_res = run_gate(str(root / "does-not-exist.toml"))
            self.assertNotEqual(missing_res.returncode, 0)
            self.assertIn("does-not-exist.toml", missing_res.stdout + missing_res.stderr)


if __name__ == "__main__":
    unittest.main()
