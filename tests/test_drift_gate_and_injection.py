import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
INJECT_SCRIPT = REPO_ROOT / "scripts" / "inject_upstream.py"


def run_inject(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(INJECT_SCRIPT), *args],
        capture_output=True,
        text=True,
        check=False,
    )


def create_simulated_upstream(root: Path) -> None:
    """Create a minimal simulated Upstream Release (v0.9.5) tree containing exact anchor contexts."""
    files: dict[str, str] = {
        "Cargo.toml": '[package]\nname = "herdr"\nversion = "0.9.5"\nedition = "2021"\n',
        "src/main.rs": """\
mod events;
use ghostty_vt as ghostty;
mod handoff_runtime;
mod input;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = Vec::new();
    if args.get(1).map(|s| s.as_str()) == Some("update") {
        let _ = update::self_update(Default::default());
    }
    Ok(())
}
""",
        "src/build_info.rs": """\
pub const BASE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn channel() -> &'static str {
    "stable"
}

pub fn build_id() -> Option<&'static str> {
    None
}

pub fn version() -> String {
    match channel() {
        "stable" => BASE_VERSION.to_string(),
        channel => match build_id() {
            Some(build_id) => format!("{BASE_VERSION}-{channel}.{build_id}"),
            None => format!("{BASE_VERSION}-{channel}"),
        },
    }
}
""",
        "src/remote/attach.rs": """\
fn remote_release_asset(asset_key: &str) -> std::io::Result<()> {
    let current_version = current_version();
    let release = manifest.release_for_version(&current_version).ok_or_else(|| {
        std::io::Error::other(format!("missing {asset_key}"))
    })?;
    let _ = release;
    Ok(())
}
""",
        "src/update.rs": """\
/// Manual self-update command (`herdr update`).
pub fn self_update(options: SelfUpdateOptions) -> Result<Version, String> {
    let channel = UpdateChannel::configured();
    let _ = (options, channel);
    Ok(Version::current())
}
""",
        "src/client/mod.rs": """\
fn setup() {
    let shell_config = client_rendered_shell.then(|| {
        shell::ClientShellConfig::from_config(&loaded_config.config)
            .with_startup_config_diagnostic(startup_config_diagnostic)
            .with_startup_onboarding(loaded_config.config.should_show_onboarding())
            .with_keybinding_source(keybinding_source)
            .with_process_endpoint_preferences(&socket_path)
    });
    let _ = shell_config;
}
""",
        "src/client/shell.rs": """\
mod global_menu;
mod graphics;
mod input;
mod input_source;
""",
        "src/client/shell/state.rs": """\
pub(crate) struct ClientShellConfig {
    pub(super) startup_config_diagnostic: Option<String>,
    pub(super) startup_onboarding: bool,
}

pub(crate) struct ClientShellState {
    pub(super) link_hover: Option<super::link_hover::LinkHover>,
    pub(super) dismissed_product_announcement: Option<(String, String)>,
}

impl ClientShellState {
    pub(crate) fn new(mut config: ClientShellConfig) -> Self {
        let preferences = config.preferences.clone();
        let local_config_diagnostic = config.startup_config_diagnostic.take();
        Self {
            config,
            link_hover: None,
            dismissed_product_announcement: None,
        }
    }

    pub(super) fn layout(&self, cols: u16, rows: u16) -> ClientShellLayout {
        self.config.layout(
            cols,
            rows,
            self.sidebar_collapsed,
            self.focused_tab_count(),
            self.sidebar_width,
        )
    }
}
""",
        "src/client/shell/config.rs": """\
impl ClientShellState {
    pub(crate) fn reload_client_config(&mut self) {
        self.reconcile_input_source();
    }
}

impl ClientShellConfig {
    pub(crate) fn from_config(config: &Config) -> Self {
        Self {
            startup_config_diagnostic: None,
            startup_onboarding: false,
        }
    }

    pub(crate) fn initial_surface_size(&self, cols: u16, rows: u16) -> ClientSurfaceSize {
        let surface = self
            .layout(cols, rows, sidebar_collapsed, 0, sidebar_width)
            .pane_surface;
        ClientSurfaceSize {
            cols: surface.width.max(1),
            rows: surface.height.max(1),
        }
    }
}
""",
        "src/client/shell/composition.rs": """\
impl ClientShellState {
    fn compose_unavailable(&mut self, cols: u16, rows: u16) -> FrameData {
        let layout = self.layout(cols, rows);
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        FrameData::from_ratatui_buffer_with_hyperlinks(&buffer, None, &[])
    }

    pub(crate) fn compose(&mut self, cols: u16, rows: u16) -> Option<ComposedFrame> {
        let layout = self.layout(cols, rows);
        if self.last_tab_bar_width != Some(layout.tab_bar.width) {
            self.last_tab_bar_width = Some(layout.tab_bar.width);
        }
        if let Some(overlay) = self.overlay.as_ref() {
            let mut composed = frame.to_ratatui_buffer()?;
            let cursor = if let ClientShellOverlay::ContextMenu(menu) = overlay {
                let rendered =
                    render::render_context_menu(&mut composed, menu, &self.config.palette)?;
                occlusion.cover(rendered.area);
                self.hits.context_menu_rows = rendered.menu_rows;
                None
            } else if let ClientShellOverlay::GlobalMenu(menu) = overlay {
                let rendered = render::render_global_menu(
                    &mut composed,
                    self.hits.global_launcher,
                    menu,
                    snapshot,
                    &self.config.palette,
                )?;
                occlusion.cover(rendered.area);
                self.hits.global_menu_rows = rendered.menu_rows;
                None
            } else {
                let rendered = render::render_client_overlay(
                    &mut composed,
                    overlay,
                    snapshot,
                    &self.endpoints,
                    &self.active_endpoint_id,
                    &self.config.keybinds,
                    &self.config.palette,
                )?;
                occlusion.cover(rendered.area);
                self.hits.overlay_primary = rendered.primary;
                rendered.cursor
            };
            frame.replace_from_ratatui_buffer_preserving_effects(&composed, cursor);
        }
        let graphics = self.compose_graphics(layout, &occlusion);
        Some(crate::client::frame_output::ComposedFrame { frame, graphics })
    }
}
""",
        "src/client/shell/mouse.rs": """\
impl ClientShellState {
    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent, outcome: &mut ClientShellInput) {
        self.update_link_hover(mouse, outcome);
        let point = (mouse.column, mouse.row);
        let _ = point;
    }
}
""",
        "src/client/shell/input.rs": """\
impl ClientShellState {
    fn handle_events(&mut self) {
        for event in events {
            match event {
                RawInputEvent::OuterFocusLost => {
                    outcome.repaint |= self.clear_link_hover();
                    self.outer_focused = Some(false);
                }
                _ => {}
            }
        }
    }

    fn route_key_press(&mut self) {
        match self.mode {
            ClientShellMode::Prefix => {
                if key.code == KeyCode::Esc {
                    self.mode = return_mode;
                    outcome.repaint = true;
                    return None;
                }
                if let Some(binding) =
                    crate::input::resolve_prefix_binding(&self.config.keybinds.keybinds, key)
                {
                    self.mode = return_mode;
                }
            }
            _ => {}
        }
    }
}
""",
        "src/client/shell/surface_patch.rs": """\
fn fast_path_blocker(state: &ClientShellState, patch: &PaneSurfacePatch) -> Option<&'static str> {
    if state.link_hover_blocks_patch(patch) {
        Some("client_surface_patch.fallback.link_hover")
    } else if state.selection.is_some() {
        Some("client_surface_patch.fallback.selection")
    } else {
        None
    }
}

impl ClientShellState {
    pub(crate) fn apply_pane_surface_patch(&mut self) {
        if let Some(area) = fast_path_area {
            self.invalidate_link_hover();
            self.reconcile_input_source();
        } else {
            self.set_pane_surface(next);
        }
    }
}
""",
        "src/client/shell/global_menu.rs": """\
pub const LABELS: &[&str] = &["blocked", "working", "new worktree", "reload config"];
""",
    }

    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")


VALID_HOST_DICT = """\
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "blocked"
zh = "等待人工确认"
detail = "Agent 已暂停，正在等待权限审批或问题回复"
usage = "prefix+o 跳转处理"

[[entries]]
en = "new worktree"
zh = "新建 Git Worktree"
detail = "基于新分支创建独立工作目录，便于多任务并行开发"
usage = "prefix+shift+g"

[[entries]]
en = "reload config"
zh = "重新加载配置"
"""

VALID_AGENT_DICT = """\
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "https://antigravity.google/docs/cli/"
verified_at = "2026-11-26"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩对话上下文"
detail = "将早期对话归纳为摘要以释放上下文空间，保留关键信息"
usage = "/compact [保留重点]"
"""


def write_valid_dicts(dict_dir: Path) -> None:
    dict_dir.mkdir(parents=True, exist_ok=True)
    (dict_dir / "host.toml").write_text(VALID_HOST_DICT, encoding="utf-8")
    (dict_dir / "agy.toml").write_text(VALID_AGENT_DICT, encoding="utf-8")


def snapshot_tree(root: Path) -> dict[str, bytes]:
    return {
        str(p.relative_to(root)): p.read_bytes()
        for p in sorted(root.rglob("*"))
        if p.is_file()
    }


class TestDriftGateAndHookAnchorInjection(unittest.TestCase):
    def test_check_only_and_full_injection_mount_hover_engine_cn_version_and_update_guard(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            upstream = root / "herdr"
            dicts = root / "dicts"
            create_simulated_upstream(upstream)
            write_valid_dicts(dicts)

            # 1. --check-only passes with exit 0 and modifies zero files
            check_res = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(dicts),
                "--check-only",
            )
            self.assertEqual(check_res.returncode, 0, msg=check_res.stdout + check_res.stderr)
            self.assertFalse((upstream / "src" / "hover_cn").exists())
            self.assertFalse((upstream / "src" / "client" / "shell" / "hover_bar.rs").exists())

            # 2. Full injection succeeds with exit 0 and mounts all modules & anchors
            apply_res = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(dicts),
            )
            self.assertEqual(apply_res.returncode, 0, msg=apply_res.stdout + apply_res.stderr)

            # Mounted Rust modules exist
            for name in ("mod.rs", "config.rs", "dict.rs", "sync.rs", "width.rs"):
                self.assertTrue((upstream / "src" / "hover_cn" / name).is_file(), msg=f"missing {name}")
            self.assertTrue((upstream / "src" / "client" / "shell" / "hover_bar.rs").is_file())

            # Key injected behaviors present in patched files
            main_rs = (upstream / "src" / "main.rs").read_text(encoding="utf-8")
            self.assertIn("mod hover_cn;", main_rs)
            self.assertIn('"sync-dicts"', main_rs)
            self.assertIn("hover_cn::execute_sync_dicts_args", main_rs)

            build_info_rs = (upstream / "src" / "build_info.rs").read_text(encoding="utf-8")
            self.assertEqual(build_info_rs.count('-cn"'), 3)

            remote_rs = (upstream / "src" / "remote" / "attach.rs").read_text(encoding="utf-8")
            self.assertIn("crate::build_info::BASE_VERSION", remote_rs)

            update_rs = (upstream / "src" / "update.rs").read_text(encoding="utf-8")
            self.assertIn("crate::hover_cn::blocked_self_update_message()", update_rs)

            client_mod_rs = (upstream / "src" / "client" / "mod.rs").read_text(encoding="utf-8")
            self.assertIn(".with_hover_cn_default()", client_mod_rs)

            shell_rs = (upstream / "src" / "client" / "shell.rs").read_text(encoding="utf-8")
            self.assertIn("mod hover_bar;", shell_rs)

            state_rs = (upstream / "src" / "client" / "shell" / "state.rs").read_text(encoding="utf-8")
            self.assertIn("hover_bar_reserved_rows", state_rs)

            config_rs = (upstream / "src" / "client" / "shell" / "config.rs").read_text(encoding="utf-8")
            self.assertIn("hover_cn_reserved_rows", config_rs)

            comp_rs = (upstream / "src" / "client" / "shell" / "composition.rs").read_text(encoding="utf-8")
            self.assertIn("render_hover_bar(&mut frame, total_rows, mode_bar", comp_rs)
            self.assertIn("render_hover_bar_unavailable(&mut frame, total_rows)", comp_rs)

            mouse_rs = (upstream / "src" / "client" / "shell" / "mouse.rs").read_text(encoding="utf-8")
            self.assertIn("update_hover_bar_mouse", mouse_rs)

            input_rs = (upstream / "src" / "client" / "shell" / "input.rs").read_text(encoding="utf-8")
            self.assertIn("handle_hover_bar_prefix_key", input_rs)
            self.assertIn("clear_hover_bar_pointer", input_rs)

            patch_rs = (upstream / "src" / "client" / "shell" / "surface_patch.rs").read_text(encoding="utf-8")
            self.assertIn("hover_bar_blocks_patch", patch_rs)
            self.assertIn("apply_hover_bar_surface_patch", patch_rs)

            # 3. Optional --cn-rev produces -cn.<rev> version identity across all channels
            upstream_rev = root / "herdr_rev"
            create_simulated_upstream(upstream_rev)
            rev_res = run_inject(
                "--upstream-dir",
                str(upstream_rev),
                "--dicts-dir",
                str(dicts),
                "--cn-rev",
                "1",
            )
            self.assertEqual(rev_res.returncode, 0, msg=rev_res.stdout + rev_res.stderr)
            rev_build_info = (upstream_rev / "src" / "build_info.rs").read_text(encoding="utf-8")
            self.assertEqual(rev_build_info.count('-cn.1"'), 3)

    def test_missing_anchor_or_missing_target_file_blocks_with_zero_mutation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dicts = root / "dicts"
            write_valid_dicts(dicts)

            # Case 1: Anchor snippet drifted in src/update.rs
            upstream_missing = root / "missing_anchor"
            create_simulated_upstream(upstream_missing)
            update_rs = upstream_missing / "src" / "update.rs"
            update_rs.write_text(
                update_rs.read_text(encoding="utf-8").replace(
                    "UpdateChannel::configured()", "UpdateChannel::from_env()"
                ),
                encoding="utf-8",
            )
            before = snapshot_tree(upstream_missing)

            res = run_inject(
                "--upstream-dir",
                str(upstream_missing),
                "--dicts-dir",
                str(dicts),
            )
            combined = res.stdout + res.stderr
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("ANCHOR_MISSING", combined)
            self.assertIn("update_block_self_update", combined)
            self.assertIn("src/update.rs", combined)
            self.assertEqual(snapshot_tree(upstream_missing), before)

            # Case 2: Required target file deleted in upstream
            upstream_no_file = root / "missing_file"
            create_simulated_upstream(upstream_no_file)
            (upstream_no_file / "src" / "build_info.rs").unlink()
            before_nf = snapshot_tree(upstream_no_file)

            res_nf = run_inject(
                "--upstream-dir",
                str(upstream_no_file),
                "--dicts-dir",
                str(dicts),
            )
            combined_nf = res_nf.stdout + res_nf.stderr
            self.assertNotEqual(res_nf.returncode, 0)
            self.assertIn("ANCHOR_FILE_MISSING", combined_nf)
            self.assertIn("build_info_cn_version", combined_nf)
            self.assertIn("src/build_info.rs", combined_nf)
            self.assertEqual(snapshot_tree(upstream_no_file), before_nf)

    def test_multi_match_anchor_blocks_with_exact_count_and_zero_mutation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            upstream = root / "multi_match"
            dicts = root / "dicts"
            create_simulated_upstream(upstream)
            write_valid_dicts(dicts)

            # Duplicate the mouse anchor snippet inside src/client/shell/mouse.rs
            mouse_rs = upstream / "src" / "client" / "shell" / "mouse.rs"
            orig = mouse_rs.read_text(encoding="utf-8")
            mouse_rs.write_text(orig + "\n" + orig, encoding="utf-8")
            before = snapshot_tree(upstream)

            res = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(dicts),
            )
            combined = res.stdout + res.stderr
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("ANCHOR_MULTI_MATCH", combined)
            self.assertIn("shell_mouse_track_hover", combined)
            self.assertIn("src/client/shell/mouse.rs", combined)
            self.assertIn("2", combined)
            self.assertEqual(snapshot_tree(upstream), before)

    def test_host_dictionary_source_drift_blocks_missing_comment_only_and_test_only_keys(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            upstream = root / "host_drift"
            create_simulated_upstream(upstream)
            # Add comment-only, #[cfg(test)] with attribute, #[cfg(all(test, unix))],
            # tests/ dir, plus genuine raw & escaped production string literals.
            (upstream / "src" / "client" / "shell" / "global_menu.rs").write_text(
                """\
// "CommentOnlyLabel"
/* "BlockCommentLabel" */
pub const LABELS: &[&str] = &[
    "blocked",
    "working",
    "new worktree",
    "reload config",
    " PREFIX ",
    "workspace has linked worktree workspaces",
    "visible_idle",
    r#"Raw String Label"#,
    "Escaped \\"Quote\\" Label",
];

pub const MULTILINE_DOC_BLOB: &str = "line one\nMultilineDocOnlyLabel\nline three";

#[cfg(all(not(test), unix))]
mod prod_unix {
    pub const PROD_NOT_TEST_LABEL: &str = "ProdNotTestLabel";
}

#[cfg(test)]
#[allow(dead_code)]
mod tests {
    const ONLY_IN_TEST: &str = "TestModuleOnlyLabel";
}

#[cfg(all(test, unix))]
mod unix_tests {
    const ONLY_IN_UNIX_TEST: &str = "UnixTestOnlyLabel";
}

#[cfg(test)]
mod external_bench;
""",
                encoding="utf-8",
            )
            (upstream / "src" / "client" / "shell" / "global_menu").mkdir(parents=True, exist_ok=True)
            (upstream / "src" / "client" / "shell" / "global_menu" / "external_bench.rs").write_text(
                'const BENCH_ONLY: &str = "ExternalTestModLabel";\n',
                encoding="utf-8",
            )
            (upstream / "src" / "client" / "shell" / "tests.rs").write_text(
                'const TESTS_RS_ONLY: &str = "TestsRsFileLabel";\n',
                encoding="utf-8",
            )
            (upstream / "src" / "client" / "shell" / "tests").mkdir(parents=True, exist_ok=True)
            (upstream / "src" / "client" / "shell" / "tests" / "ui_test.rs").write_text(
                'const TEST_FILE_LABEL: &str = "SeparateTestFileLabel";\n',
                encoding="utf-8",
            )
            before = snapshot_tree(upstream)

            # 1. Production raw, escaped, padded UI badge, and #[cfg(all(not(test), unix))] literals MUST pass
            valid_dicts = root / "valid_dicts"
            valid_dicts.mkdir()
            (valid_dicts / "host.toml").write_text(
                VALID_HOST_DICT
                + '\n[[entries]]\nen = "PREFIX"\nzh = "前缀命令模式"\n'
                + '\n[[entries]]\nen = "Raw String Label"\nzh = "原始字符串标签"\n'
                + '\n[[entries]]\nen = \'Escaped "Quote" Label\'\nzh = "转义引号标签"\n'
                + '\n[[entries]]\nen = "ProdNotTestLabel"\nzh = "非测试生产标签"\n',
                encoding="utf-8",
            )
            ok = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(valid_dicts),
                "--check-only",
            )
            self.assertEqual(ok.returncode, 0, msg=ok.stdout + ok.stderr)

            # 2. Missing, partial-word substring, multiline-doc-only, comment-only, and test-only keys MUST fail
            drifted_keys = [
                "CompletelyMissingUiWord",
                "spaces",  # must NOT match "workspaces"
                "idle",  # must NOT match "visible_idle"
                "MultilineDocOnlyLabel",
                "CommentOnlyLabel",
                "BlockCommentLabel",
                "TestModuleOnlyLabel",
                "UnixTestOnlyLabel",
                "ExternalTestModLabel",
                "TestsRsFileLabel",
                "SeparateTestFileLabel",
            ]
            for idx, drifted in enumerate(drifted_keys):
                with self.subTest(drifted_key=drifted):
                    d_dir = root / f"drift_{idx}"
                    d_dir.mkdir()
                    (d_dir / "host.toml").write_text(
                        VALID_HOST_DICT + f'\n[[entries]]\nen = "{drifted}"\nzh = "漂移测试词条"\n',
                        encoding="utf-8",
                    )
                    res = run_inject(
                        "--upstream-dir",
                        str(upstream),
                        "--dicts-dir",
                        str(d_dir),
                    )
                    combined = res.stdout + res.stderr
                    self.assertNotEqual(res.returncode, 0, msg=f"{drifted} should fail Drift gate")
                    self.assertIn("HOST_DICT_DRIFT", combined)
                    self.assertIn("host.toml", combined)
                    self.assertIn(drifted, combined)
                    self.assertEqual(snapshot_tree(upstream), before)

    def test_dictionary_static_gate_already_injected_and_invalid_cn_rev_block_before_mutation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            upstream = root / "herdr"
            create_simulated_upstream(upstream)
            before = snapshot_tree(upstream)

            # Static gate cases: duplicate key, missing zh, zh width overflow, missing host dict
            bad_dict_cases = [
                (
                    "dup_key",
                    "host.toml",
                    VALID_HOST_DICT + '\n[[entries]]\nen = "blocked"\nzh = "重复等待确认"\n',
                    "duplicate",
                ),
                (
                    "missing_zh",
                    "host.toml",
                    VALID_HOST_DICT + '\n[[entries]]\nen = "working"\n',
                    "zh",
                ),
                (
                    "zh_too_long",
                    "host.toml",
                    VALID_HOST_DICT + '\n[[entries]]\nen = "working"\nzh = "这是一个故意超过十个汉字长度限制的超长核心短译"\n',
                    "zh",
                ),
                (
                    "missing_host_dict",
                    "agy.toml",
                    VALID_AGENT_DICT,
                    "HOST_DICT_MISSING",
                ),
            ]
            for name, filename, content, hint in bad_dict_cases:
                with self.subTest(case=name):
                    d_dir = root / f"bad_{name}"
                    d_dir.mkdir()
                    (d_dir / filename).write_text(content, encoding="utf-8")
                    res = run_inject(
                        "--upstream-dir",
                        str(upstream),
                        "--dicts-dir",
                        str(d_dir),
                    )
                    combined = res.stdout + res.stderr
                    self.assertNotEqual(res.returncode, 0, msg=f"{name} must block injection")
                    self.assertIn(hint, combined)
                    self.assertEqual(snapshot_tree(upstream), before)

            # Invalid --cn-rev must block before mutation
            good_dicts = root / "good_dicts"
            write_valid_dicts(good_dicts)
            bad_rev = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(good_dicts),
                "--cn-rev",
                "1;rm -rf",
            )
            self.assertNotEqual(bad_rev.returncode, 0)
            self.assertIn("INVALID_CN_REV", bad_rev.stdout + bad_rev.stderr)
            self.assertEqual(snapshot_tree(upstream), before)

            # Inject once cleanly, then second run MUST fail with ALREADY_INJECTED
            first = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(good_dicts),
            )
            self.assertEqual(first.returncode, 0, msg=first.stdout + first.stderr)
            after_first = snapshot_tree(upstream)

            second = run_inject(
                "--upstream-dir",
                str(upstream),
                "--dicts-dir",
                str(good_dicts),
            )
            self.assertNotEqual(second.returncode, 0)
            self.assertIn("ALREADY_INJECTED", second.stdout + second.stderr)
            self.assertEqual(snapshot_tree(upstream), after_first)

    def test_hover_cn_sources_avoid_crate_root_imports(self) -> None:
        hover_src = REPO_ROOT / "crates" / "hover_cn" / "src"
        for rs_file in sorted(hover_src.glob("*.rs")):
            text = rs_file.read_text(encoding="utf-8")
            self.assertNotIn(
                "crate::",
                text,
                msg=f"{rs_file.name} must use super::/self:: instead of crate:: so it compiles when injected as herdr's src/hover_cn/ submodule",
            )


if __name__ == "__main__":
    unittest.main()
