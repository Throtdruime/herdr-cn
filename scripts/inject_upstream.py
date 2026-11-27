#!/usr/bin/env python3
"""Pre-build Drift gate and Hook Anchor injector for herdr-cn.

Validates:
1. All external dictionary TOML files via scripts/check_dicts.py static rules.
2. Zero source Drift for every Host Dictionary trigger key (`en`) against
   production Rust string literals in the target Upstream Release source tree.
3. Exact single-occurrence matching (`count == 1`) for every Hook Anchor context
   snippet in the target Upstream Release source tree.

Only when every check passes (and `--check-only` is not set) does this script
mount `src/hover_cn/`, `src/client/shell/hover_bar.rs`, and apply all Hook Anchor
replacements. Any failure exits non-zero with zero mutations to `--upstream-dir`.
"""

from __future__ import annotations

import argparse
import re
import shutil
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import check_dicts  # noqa: E402

HOVER_CN_SRC_DIR = REPO_ROOT / "crates" / "hover_cn" / "src"
HOVER_BAR_TEMPLATE = REPO_ROOT / "inject" / "hover_bar.rs"
HOVER_CN_FILES = ("mod.rs", "config.rs", "dict.rs", "menu.rs", "sync.rs", "width.rs")
CN_REV_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
CFG_MOD_RE = re.compile(
    r"#\[cfg\(([^\]]*)\)\]\s*"
    r"(?:#\[[^\]]*\]\s*)*"
    r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*(\{|;)"
)


@dataclass(frozen=True)
class HookAnchor:
    anchor_id: str
    rel_path: str
    anchor: str
    replacement: str


def build_hook_anchors(cn_rev: str | None = None) -> tuple[HookAnchor, ...]:
    version_suffix = f"cn.{cn_rev}" if cn_rev else "cn"
    return (
        HookAnchor(
            anchor_id="main_mod_hover_cn",
            rel_path="src/main.rs",
            anchor="use ghostty_vt as ghostty;\nmod handoff_runtime;",
            replacement="use ghostty_vt as ghostty;\nmod handoff_runtime;\n#[allow(dead_code, unused_imports)]\nmod hover_cn;",
        ),
        HookAnchor(
            anchor_id="main_sync_dicts_cli",
            rel_path="src/main.rs",
            anchor='    if args.get(1).map(|s| s.as_str()) == Some("update") {',
            replacement=(
                '    if args.get(1).map(|s| s.as_str()) == Some("sync-dicts") {\n'
                "        std::process::exit(hover_cn::execute_sync_dicts_args(&args[2..]));\n"
                "    }\n\n"
                '    if args.get(1).map(|s| s.as_str()) == Some("update") {'
            ),
        ),
        HookAnchor(
            anchor_id="build_info_cn_version",
            rel_path="src/build_info.rs",
            anchor=(
                "pub fn version() -> String {\n"
                "    match channel() {\n"
                '        "stable" => BASE_VERSION.to_string(),\n'
                "        channel => match build_id() {\n"
                '            Some(build_id) => format!("{BASE_VERSION}-{channel}.{build_id}"),\n'
                '            None => format!("{BASE_VERSION}-{channel}"),\n'
                "        },\n"
                "    }\n"
                "}"
            ),
            replacement=(
                "pub fn version() -> String {\n"
                "    match channel() {\n"
                f'        "stable" => format!("{{BASE_VERSION}}-{version_suffix}"),\n'
                "        channel => match build_id() {\n"
                f'            Some(build_id) => format!("{{BASE_VERSION}}-{{channel}}.{{build_id}}-{version_suffix}"),\n'
                f'            None => format!("{{BASE_VERSION}}-{{channel}}-{version_suffix}"),\n'
                "        },\n"
                "    }\n"
                "}"
            ),
        ),
        HookAnchor(
            anchor_id="remote_release_base_version_fallback",
            rel_path="src/remote/attach.rs",
            anchor="    let release = manifest.release_for_version(&current_version).ok_or_else(|| {",
            replacement=(
                "    let release = manifest\n"
                "        .release_for_version(&current_version)\n"
                "        .or_else(|| manifest.release_for_version(crate::build_info::BASE_VERSION))\n"
                "        .ok_or_else(|| {"
            ),
        ),
        HookAnchor(
            anchor_id="update_block_self_update",
            rel_path="src/update.rs",
            anchor=(
                "pub fn self_update(options: SelfUpdateOptions) -> Result<Version, String> {\n"
                "    let channel = UpdateChannel::configured();"
            ),
            replacement=(
                "pub fn self_update(options: SelfUpdateOptions) -> Result<Version, String> {\n"
                "    if let Some(message) = crate::hover_cn::blocked_self_update_message() {\n"
                "        let _ = options;\n"
                "        return Err(message);\n"
                "    }\n"
                "    let channel = UpdateChannel::configured();"
            ),
        ),
        HookAnchor(
            anchor_id="client_mod_enable_hover_cn",
            rel_path="src/client/mod.rs",
            anchor=(
                "        shell::ClientShellConfig::from_config(&loaded_config.config)\n"
                "            .with_startup_config_diagnostic(startup_config_diagnostic)\n"
                "            .with_startup_onboarding(loaded_config.config.should_show_onboarding())\n"
                "            .with_keybinding_source(keybinding_source)\n"
                "            .with_process_endpoint_preferences(&socket_path)"
            ),
            replacement=(
                "        shell::ClientShellConfig::from_config(&loaded_config.config)\n"
                "            .with_startup_config_diagnostic(startup_config_diagnostic)\n"
                "            .with_startup_onboarding(loaded_config.config.should_show_onboarding())\n"
                "            .with_keybinding_source(keybinding_source)\n"
                "            .with_process_endpoint_preferences(&socket_path)\n"
                "            .with_hover_cn_default()"
            ),
        ),
        HookAnchor(
            anchor_id="shell_mod_declare_hover_bar",
            rel_path="src/client/shell.rs",
            anchor="mod global_menu;\nmod graphics;\nmod input;",
            replacement="mod global_menu;\nmod graphics;\nmod hover_bar;\nmod input;",
        ),
        HookAnchor(
            anchor_id="shell_config_struct_field",
            rel_path="src/client/shell/state.rs",
            anchor=(
                "    pub(super) startup_config_diagnostic: Option<String>,\n"
                "    pub(super) startup_onboarding: bool,\n"
                "}"
            ),
            replacement=(
                "    pub(super) startup_config_diagnostic: Option<String>,\n"
                "    pub(super) startup_onboarding: bool,\n"
                "    pub(super) hover_cn: Option<crate::hover_cn::HoverEngine>,\n"
                "}"
            ),
        ),
        HookAnchor(
            anchor_id="shell_state_struct_field",
            rel_path="src/client/shell/state.rs",
            anchor="    pub(super) dismissed_product_announcement: Option<(String, String)>,\n}",
            replacement=(
                "    pub(super) dismissed_product_announcement: Option<(String, String)>,\n"
                "    pub(super) hover_bar: Option<super::hover_bar::ClientHoverBar>,\n"
                "}"
            ),
        ),
        HookAnchor(
            anchor_id="shell_state_new_take_hover_cn",
            rel_path="src/client/shell/state.rs",
            anchor=(
                "    pub(crate) fn new(mut config: ClientShellConfig) -> Self {\n"
                "        let preferences = config.preferences.clone();\n"
                "        let local_config_diagnostic = config.startup_config_diagnostic.take();"
            ),
            replacement=(
                "    pub(crate) fn new(mut config: ClientShellConfig) -> Self {\n"
                "        let preferences = config.preferences.clone();\n"
                "        let local_config_diagnostic = config.startup_config_diagnostic.take();\n"
                "        let hover_bar = config\n"
                "            .hover_cn\n"
                "            .take()\n"
                "            .map(super::hover_bar::ClientHoverBar::new);"
            ),
        ),
        HookAnchor(
            anchor_id="shell_state_new_init",
            rel_path="src/client/shell/state.rs",
            anchor="            dismissed_product_announcement: None,\n        }",
            replacement=(
                "            dismissed_product_announcement: None,\n"
                "            hover_bar,\n"
                "        }"
            ),
        ),
        HookAnchor(
            anchor_id="shell_state_layout_reserve_row",
            rel_path="src/client/shell/state.rs",
            anchor=(
                "    pub(super) fn layout(&self, cols: u16, rows: u16) -> ClientShellLayout {\n"
                "        self.config.layout(\n"
                "            cols,\n"
                "            rows,\n"
                "            self.sidebar_collapsed,\n"
                "            self.focused_tab_count(),\n"
                "            self.sidebar_width,\n"
                "        )\n"
                "    }"
            ),
            replacement=(
                "    pub(super) fn layout(&self, cols: u16, rows: u16) -> ClientShellLayout {\n"
                "        let content_rows = rows.saturating_sub(self.hover_bar_reserved_rows(rows));\n"
                "        self.config.layout(\n"
                "            cols,\n"
                "            content_rows,\n"
                "            self.sidebar_collapsed,\n"
                "            self.focused_tab_count(),\n"
                "            self.sidebar_width,\n"
                "        )\n"
                "    }"
            ),
        ),
        HookAnchor(
            anchor_id="shell_config_from_config_init",
            rel_path="src/client/shell/config.rs",
            anchor=(
                "            startup_config_diagnostic: None,\n"
                "            startup_onboarding: false,\n"
                "        }"
            ),
            replacement=(
                "            startup_config_diagnostic: None,\n"
                "            startup_onboarding: false,\n"
                "            hover_cn: None,\n"
                "        }"
            ),
        ),
        HookAnchor(
            anchor_id="shell_config_initial_surface_size",
            rel_path="src/client/shell/config.rs",
            anchor=(
                "        let surface = self\n"
                "            .layout(cols, rows, sidebar_collapsed, 0, sidebar_width)\n"
                "            .pane_surface;"
            ),
            replacement=(
                "        let content_rows = rows.saturating_sub(self.hover_cn_reserved_rows(rows));\n"
                "        let surface = self\n"
                "            .layout(cols, content_rows, sidebar_collapsed, 0, sidebar_width)\n"
                "            .pane_surface;"
            ),
        ),
        HookAnchor(
            anchor_id="composition_unavailable_reserve_rows",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "    fn compose_unavailable(&mut self, cols: u16, rows: u16) -> FrameData {\n"
                "        let layout = self.layout(cols, rows);\n"
                "        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));"
            ),
            replacement=(
                "    fn compose_unavailable(&mut self, cols: u16, rows: u16) -> FrameData {\n"
                "        let layout = self.layout(cols, rows);\n"
                "        let total_rows = rows;\n"
                "        let rows = total_rows.saturating_sub(self.hover_bar_reserved_rows(total_rows));\n"
                "        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));"
            ),
        ),
        HookAnchor(
            anchor_id="composition_unavailable_render_hover_bar",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "        FrameData::from_ratatui_buffer_with_hyperlinks(&buffer, None, &[])\n"
                "    }"
            ),
            replacement=(
                "        let mut frame = FrameData::from_ratatui_buffer_with_hyperlinks(&buffer, None, &[]);\n"
                "        self.render_hover_bar_unavailable(&mut frame, total_rows);\n"
                "        frame\n"
                "    }"
            ),
        ),
        HookAnchor(
            anchor_id="composition_compose_reserve_rows",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "        let layout = self.layout(cols, rows);\n"
                "        if self.last_tab_bar_width != Some(layout.tab_bar.width) {"
            ),
            replacement=(
                "        let layout = self.layout(cols, rows);\n"
                "        let total_rows = rows;\n"
                "        let rows = total_rows.saturating_sub(self.hover_bar_reserved_rows(total_rows));\n"
                "        if self.last_tab_bar_width != Some(layout.tab_bar.width) {"
            ),
        ),
        HookAnchor(
            anchor_id="composition_overlay_context_area",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "        if let Some(overlay) = self.overlay.as_ref() {\n"
                "            let mut composed = frame.to_ratatui_buffer()?;\n"
                "            let cursor = if let ClientShellOverlay::ContextMenu(menu) = overlay {\n"
                "                let rendered =\n"
                "                    render::render_context_menu(&mut composed, menu, &self.config.palette)?;\n"
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.context_menu_rows = rendered.menu_rows;"
            ),
            replacement=(
                "        let mut overlay_area = None;\n"
                "        if let Some(overlay) = self.overlay.as_ref() {\n"
                "            let mut composed = frame.to_ratatui_buffer()?;\n"
                "            let cursor = if let ClientShellOverlay::ContextMenu(menu) = overlay {\n"
                "                let rendered =\n"
                "                    render::render_context_menu(&mut composed, menu, &self.config.palette)?;\n"
                "                overlay_area = Some(rendered.area);\n"
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.context_menu_rows = rendered.menu_rows;"
            ),
        ),
        HookAnchor(
            anchor_id="composition_overlay_global_area",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.global_menu_rows = rendered.menu_rows;"
            ),
            replacement=(
                "                overlay_area = Some(rendered.area);\n"
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.global_menu_rows = rendered.menu_rows;"
            ),
        ),
        HookAnchor(
            anchor_id="composition_overlay_client_area",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.overlay_primary = rendered.primary;"
            ),
            replacement=(
                "                overlay_area = Some(rendered.area);\n"
                "                occlusion.cover(rendered.area);\n"
                "                self.hits.overlay_primary = rendered.primary;"
            ),
        ),
        HookAnchor(
            anchor_id="composition_render_hover_bar",
            rel_path="src/client/shell/composition.rs",
            anchor=(
                "        let graphics = self.compose_graphics(layout, &occlusion);\n"
                "        Some(crate::client::frame_output::ComposedFrame { frame, graphics })"
            ),
            replacement=(
                "        self.render_hover_bar(&mut frame, total_rows, mode_bar, overlay_area, &mut occlusion);\n"
                "        let graphics = self.compose_graphics(layout, &occlusion);\n"
                "        Some(crate::client::frame_output::ComposedFrame { frame, graphics })"
            ),
        ),
        HookAnchor(
            anchor_id="shell_mouse_track_hover",
            rel_path="src/client/shell/mouse.rs",
            anchor=(
                "    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent, outcome: &mut ClientShellInput) {\n"
                "        self.update_link_hover(mouse, outcome);"
            ),
            replacement=(
                "    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent, outcome: &mut ClientShellInput) {\n"
                "        self.update_link_hover(mouse, outcome);\n"
                "        self.update_hover_bar_mouse(mouse, outcome);"
            ),
        ),
        HookAnchor(
            anchor_id="shell_input_outer_focus_lost",
            rel_path="src/client/shell/input.rs",
            anchor=(
                "                RawInputEvent::OuterFocusLost => {\n"
                "                    outcome.repaint |= self.clear_link_hover();"
            ),
            replacement=(
                "                RawInputEvent::OuterFocusLost => {\n"
                "                    outcome.repaint |= self.clear_link_hover();\n"
                "                    outcome.repaint |= self.clear_hover_bar_pointer();"
            ),
        ),
        HookAnchor(
            anchor_id="shell_input_prefix_shortcuts",
            rel_path="src/client/shell/input.rs",
            anchor=(
                "                if key.code == KeyCode::Esc {\n"
                "                    self.mode = return_mode;\n"
                "                    outcome.repaint = true;\n"
                "                    return None;\n"
                "                }\n"
                "                if let Some(binding) =\n"
                "                    crate::input::resolve_prefix_binding(&self.config.keybinds.keybinds, key)"
            ),
            replacement=(
                "                if key.code == KeyCode::Esc {\n"
                "                    self.mode = return_mode;\n"
                "                    outcome.repaint = true;\n"
                "                    return None;\n"
                "                }\n"
                "                if self.handle_hover_bar_prefix_key(key, outcome) {\n"
                "                    self.mode = return_mode;\n"
                "                    outcome.repaint = true;\n"
                "                    return None;\n"
                "                }\n"
                "                if let Some(binding) =\n"
                "                    crate::input::resolve_prefix_binding(&self.config.keybinds.keybinds, key)"
            ),
        ),
        HookAnchor(
            anchor_id="shell_surface_patch_hover_guard",
            rel_path="src/client/shell/surface_patch.rs",
            anchor=(
                '        Some("client_surface_patch.fallback.link_hover")\n'
                "    } else if state.selection.is_some() {"
            ),
            replacement=(
                '        Some("client_surface_patch.fallback.link_hover")\n'
                "    } else if state.hover_bar_blocks_patch(patch) {\n"
                '        Some("client_surface_patch.fallback.hover_bar")\n'
                "    } else if state.selection.is_some() {"
            ),
        ),
        HookAnchor(
            anchor_id="shell_surface_patch_sync_cached_frame",
            rel_path="src/client/shell/surface_patch.rs",
            anchor=(
                "            self.invalidate_link_hover();\n"
                "            self.reconcile_input_source();\n"
                "        } else {"
            ),
            replacement=(
                "            self.apply_hover_bar_surface_patch(area, &patch);\n"
                "            self.invalidate_link_hover();\n"
                "            self.reconcile_input_source();\n"
                "        } else {"
            ),
        ),
    )


def _unescape_rust_string(raw: str) -> str:
    out: list[str] = []
    i = 0
    n = len(raw)
    while i < n:
        ch = raw[i]
        if ch != "\\" or i + 1 >= n:
            out.append(ch)
            i += 1
            continue
        nxt = raw[i + 1]
        if nxt == "n":
            out.append("\n")
            i += 2
        elif nxt == "r":
            out.append("\r")
            i += 2
        elif nxt == "t":
            out.append("\t")
            i += 2
        elif nxt == "0":
            out.append("\0")
            i += 2
        elif nxt in ('"', "'", "\\"):
            out.append(nxt)
            i += 2
        elif nxt == "\n":
            i += 2
            while i < n and raw[i] in (" ", "\t", "\r", "\n"):
                i += 1
        elif nxt == "x" and i + 3 < n:
            try:
                out.append(chr(int(raw[i + 2 : i + 4], 16)))
                i += 4
            except ValueError:
                out.append(ch)
                i += 1
        elif nxt == "u" and i + 2 < n and raw[i + 2] == "{":
            close = raw.find("}", i + 3)
            if close != -1:
                try:
                    out.append(chr(int(raw[i + 3 : close].replace("_", ""), 16)))
                    i = close + 1
                    continue
                except ValueError:
                    pass
            out.append(ch)
            i += 1
        else:
            out.append(nxt)
            i += 2
    return "".join(out)


def _is_cfg_test_expr(expr: str) -> bool:
    compact = re.sub(r"\s+", "", expr)
    if compact == "test":
        return True
    if compact.startswith("all(") and compact.endswith(")"):
        inner = compact[4:-1]
        inner_without_not = re.sub(r"not\([^)]*\)", "", inner)
        return re.search(r"\btest\b", inner_without_not) is not None
    return False


def _scan_char_literal_end(source: str, start: int) -> int | None:
    n = len(source)
    if start + 2 >= n:
        return None
    if source[start + 1] == "\\":
        j = start + 2
        if j >= n:
            return None
        if source[j] == "u" and j + 1 < n and source[j + 1] == "{":
            close = source.find("}", j + 2)
            if close != -1 and close + 1 < n and source[close + 1] == "'":
                return close + 2
            return None
        if source[j] == "x" and j + 3 < n and source[j + 3] == "'":
            return j + 4
        if j + 1 < n and source[j + 1] == "'":
            return j + 2
        return None
    if source[start + 1] != "'" and source[start + 1] != "\n" and source[start + 2] == "'":
        return start + 3
    return None


def _scan_quoted_string(source: str, quote_start: int) -> tuple[int, str]:
    """Scan a Rust double-quoted string starting at `quote_start`; return (end_idx, unescaped)."""
    n = len(source)
    j = quote_start + 1
    while j < n:
        if source[j] == "\\":
            j += 2
        elif source[j] == '"':
            return j + 1, _unescape_rust_string(source[quote_start + 1 : j])
        else:
            j += 1
    return n, _unescape_rust_string(source[quote_start + 1 :])


def _iter_rust_non_code_spans(source: str):
    """Yield (kind, start, end, string_value) for comments, strings, and char literals."""
    i = 0
    n = len(source)
    while i < n:
        if source.startswith("//", i):
            end = source.find("\n", i + 2)
            end = n if end == -1 else end
            yield ("comment", i, end, None)
            i = end
            continue
        if source.startswith("/*", i):
            depth = 1
            end = i + 2
            while end < n and depth > 0:
                if source.startswith("/*", end):
                    depth += 1
                    end += 2
                elif source.startswith("*/", end):
                    depth -= 1
                    end += 2
                else:
                    end += 1
            yield ("comment", i, end, None)
            i = end
            continue
        # Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        if source[i] == "r" or (source[i] in ("b", "c") and i + 1 < n and source[i + 1] == "r"):
            prefix_start = i
            r_idx = i + 1 if source[i] in ("b", "c") else i
            if prefix_start == 0 or not (
                source[prefix_start - 1].isalnum() or source[prefix_start - 1] == "_"
            ):
                q = r_idx + 1
                while q < n and source[q] == "#":
                    q += 1
                if q < n and source[q] == '"':
                    hashes = q - r_idx - 1
                    closing = '"' + "#" * hashes
                    end = source.find(closing, q + 1)
                    if end == -1:
                        yield ("string", prefix_start, n, source[q + 1 :])
                        return
                    yield ("string", prefix_start, end + len(closing), source[q + 1 : end])
                    i = end + len(closing)
                    continue
        # Byte / C string prefix before normal quote: b"...", c"..."
        if source[i] in ("b", "c") and i + 1 < n and source[i + 1] == '"':
            if i == 0 or not (source[i - 1].isalnum() or source[i - 1] == "_"):
                end, value = _scan_quoted_string(source, i + 1)
                yield ("string", i, end, value)
                i = end
                continue
        if source[i] == '"':
            end, value = _scan_quoted_string(source, i)
            yield ("string", i, end, value)
            i = end
            continue
        if source[i] == "'":
            end = _scan_char_literal_end(source, i)
            if end is not None:
                yield ("char", i, end, None)
                i = end
                continue
        i += 1


def _mask_comments_and_strings(source: str) -> str:
    chars = list(source)
    for _kind, start, end, _val in _iter_rust_non_code_spans(source):
        for k in range(start, end):
            if chars[k] != "\n":
                chars[k] = " "
    return "".join(chars)


def _strip_cfg_test_modules(source: str) -> tuple[str, list[str]]:
    """Mask inline #[cfg(test)] mod blocks and return external #[cfg(test)] mod names."""
    masked = _mask_comments_and_strings(source)
    chars = list(source)
    external_test_mods: list[str] = []
    pos = 0
    while match := CFG_MOD_RE.search(masked, pos):
        cfg_expr, mod_name, delim = match.group(1), match.group(2), match.group(3)
        if not _is_cfg_test_expr(cfg_expr):
            pos = match.end()
            continue
        if delim == ";":
            external_test_mods.append(mod_name)
            pos = match.end()
            continue
        brace_idx = match.end() - 1
        depth = 0
        idx = brace_idx
        while idx < len(masked):
            if masked[idx] == "{":
                depth += 1
            elif masked[idx] == "}":
                depth -= 1
                if depth == 0:
                    idx += 1
                    break
            idx += 1
        for k in range(match.start(), idx):
            if chars[k] != "\n":
                chars[k] = " "
        pos = idx
    return "".join(chars), external_test_mods


def _is_production_rust_file(rel_path: Path) -> bool:
    if rel_path.suffix != ".rs":
        return False
    parts = rel_path.parts
    if "tests" in parts:
        return False
    if parts[:2] == ("src", "hover_cn"):
        return False
    if (
        rel_path.name == "tests.rs"
        or rel_path.name.endswith("_tests.rs")
        or rel_path.name == "test_support.rs"
    ):
        return False
    return True


def _resolve_external_mod_exclusions(declaring_rel: Path, mod_name: str) -> tuple[Path, Path]:
    if declaring_rel.name in ("mod.rs", "lib.rs", "main.rs"):
        base_dir = declaring_rel.parent
    else:
        base_dir = declaring_rel.parent / declaring_rel.stem
    return (base_dir / f"{mod_name}.rs", base_dir / mod_name)


def collect_upstream_string_literals(upstream_dir: Path) -> list[str]:
    src_dir = upstream_dir / "src"
    if not src_dir.is_dir():
        return []

    sources: dict[Path, str] = {}
    excluded_files: set[Path] = set()
    excluded_dirs: set[Path] = set()

    for rs_path in sorted(src_dir.rglob("*.rs")):
        rel = rs_path.relative_to(upstream_dir)
        if not _is_production_rust_file(rel):
            continue
        try:
            text = rs_path.read_text(encoding="utf-8")
        except OSError:
            continue
        prod, ext_mods = _strip_cfg_test_modules(text)
        sources[rel] = prod
        for mod_name in ext_mods:
            mod_file, mod_dir = _resolve_external_mod_exclusions(rel, mod_name)
            excluded_files.add(mod_file)
            excluded_dirs.add(mod_dir)

    literals: list[str] = []
    for rel, prod in sources.items():
        if rel in excluded_files or any(
            rel.is_relative_to(excl_dir) for excl_dir in excluded_dirs
        ):
            continue
        literals.extend(
            val
            for kind, _start, _end, val in _iter_rust_non_code_spans(prod)
            if kind == "string" and val is not None and "\n" not in val
        )
    return literals


def _host_trigger_pattern(key: str) -> re.Pattern[str]:
    escaped = re.escape(key)
    prefix = r"(?<![A-Za-z0-9_])" if re.match(r"[A-Za-z0-9_]", key[0]) else ""
    suffix = r"(?![A-Za-z0-9_])" if re.match(r"[A-Za-z0-9_]", key[-1]) else ""
    return re.compile(f"{prefix}{escaped}{suffix}")


def _matches_host_trigger_key(key: str, single_line_literals: list[str]) -> bool:
    if not key:
        return False
    pattern = _host_trigger_pattern(key)
    return any(pattern.search(lit) is not None for lit in single_line_literals)


def validate_dictionaries_and_host_drift(
    upstream_dir: Path, dicts_dir: Path
) -> list[str]:
    errors: list[str] = []
    files, resolve_errors = check_dicts.resolve_targets([dicts_dir])
    errors.extend(resolve_errors)
    if resolve_errors:
        return errors

    host_dicts: list[tuple[Path, list[str]]] = []
    for path in files:
        file_errors = check_dicts.validate_dictionary_file(path)
        errors.extend(file_errors)
        if file_errors:
            continue
        with path.open("rb") as fh:
            data = tomllib.load(fh)
        meta = data.get("meta", {})
        if meta.get("kind") == "host":
            keys = [entry["en"] for entry in data.get("entries", [])]
            host_dicts.append((path, keys))

    if not errors and not host_dicts:
        errors.append(
            f"HOST_DICT_MISSING: no Host Dictionary (kind='host') found in {dicts_dir}"
        )
        return errors

    if host_dicts:
        literals = collect_upstream_string_literals(upstream_dir)
        for dict_path, trigger_keys in host_dicts:
            for key in trigger_keys:
                if not _matches_host_trigger_key(key, literals):
                    errors.append(
                        f"HOST_DICT_DRIFT: {dict_path.name}: trigger key {key!r} not found in upstream production Rust string literals"
                    )

    return errors


def validate_hook_anchors(
    upstream_dir: Path, anchors: tuple[HookAnchor, ...]
) -> tuple[dict[str, str], list[str]]:
    errors: list[str] = []
    file_cache: dict[str, str] = {}

    if (upstream_dir / "src" / "hover_cn").exists() or (
        upstream_dir / "src" / "client" / "shell" / "hover_bar.rs"
    ).exists():
        errors.append(
            "ALREADY_INJECTED: upstream tree already contains src/hover_cn or src/client/shell/hover_bar.rs; start from a clean Upstream Release snapshot"
        )

    for hook in anchors:
        if hook.rel_path not in file_cache:
            target_path = upstream_dir / hook.rel_path
            if not target_path.is_file():
                errors.append(
                    f"ANCHOR_FILE_MISSING: [{hook.anchor_id}] target file not found: {hook.rel_path}"
                )
                file_cache[hook.rel_path] = ""
                continue
            file_cache[hook.rel_path] = target_path.read_text(encoding="utf-8")

        content = file_cache[hook.rel_path]
        if not content:
            continue
        count = content.count(hook.anchor)
        if count == 0:
            errors.append(
                f"ANCHOR_MISSING: [{hook.anchor_id}] in {hook.rel_path}: expected 1 match, found 0"
            )
        elif count > 1:
            errors.append(
                f"ANCHOR_MULTI_MATCH: [{hook.anchor_id}] in {hook.rel_path}: expected 1 unique match, found {count}"
            )

    return file_cache, errors


def validate_injection_assets() -> list[str]:
    errors: list[str] = []
    for filename in HOVER_CN_FILES:
        path = HOVER_CN_SRC_DIR / filename
        if not path.is_file():
            errors.append(f"ASSET_MISSING: required hover_cn source missing: {path}")
    if not HOVER_BAR_TEMPLATE.is_file():
        errors.append(f"ASSET_MISSING: required hover_bar template missing: {HOVER_BAR_TEMPLATE}")
    return errors


def apply_injection(
    upstream_dir: Path,
    anchors: tuple[HookAnchor, ...],
    file_cache: dict[str, str],
) -> None:
    updated_contents = dict(file_cache)
    for hook in anchors:
        text = updated_contents[hook.rel_path]
        count = text.count(hook.anchor)
        if count != 1:
            raise RuntimeError(
                f"internal invariant violated for [{hook.anchor_id}] in {hook.rel_path}: count={count}"
            )
        updated_contents[hook.rel_path] = text.replace(hook.anchor, hook.replacement, 1)

    hover_cn_dest = upstream_dir / "src" / "hover_cn"
    hover_cn_dest.mkdir(parents=True, exist_ok=True)
    for filename in HOVER_CN_FILES:
        shutil.copy2(HOVER_CN_SRC_DIR / filename, hover_cn_dest / filename)

    hover_bar_dest = upstream_dir / "src" / "client" / "shell" / "hover_bar.rs"
    hover_bar_dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(HOVER_BAR_TEMPLATE, hover_bar_dest)

    for rel_path, new_text in updated_contents.items():
        if new_text != file_cache[rel_path]:
            (upstream_dir / rel_path).write_text(new_text, encoding="utf-8")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run strict Drift gate (dictionaries + Host Dictionary + Hook Anchors) and inject herdr-cn into an Upstream Release snapshot."
    )
    parser.add_argument(
        "--upstream-dir",
        type=Path,
        required=True,
        help="Path to clean herdr Upstream Release source directory",
    )
    parser.add_argument(
        "--dicts-dir",
        type=Path,
        required=True,
        help="Path to dictionary directory (validated statically and against upstream source for Host Dictionary Drift)",
    )
    parser.add_argument(
        "--cn-rev",
        default=None,
        help="Optional custom revision identifier appended as -cn.<rev> (default: -cn)",
    )
    parser.add_argument(
        "--check-only",
        action="store_true",
        help="Run all Drift and static gates without mutating --upstream-dir",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    upstream_dir: Path = args.upstream_dir
    dicts_dir: Path = args.dicts_dir
    cn_rev: str | None = args.cn_rev

    errors: list[str] = []
    if cn_rev is not None and not CN_REV_RE.match(cn_rev):
        errors.append(
            f"INVALID_CN_REV: --cn-rev must match {CN_REV_RE.pattern}, got {cn_rev!r}"
        )
    if not upstream_dir.is_dir():
        errors.append(f"UPSTREAM_DIR_MISSING: directory does not exist: {upstream_dir}")

    errors.extend(validate_injection_assets())

    anchors = build_hook_anchors(cn_rev)
    file_cache: dict[str, str] = {}
    if upstream_dir.is_dir():
        errors.extend(validate_dictionaries_and_host_drift(upstream_dir, dicts_dir))
        file_cache, anchor_errors = validate_hook_anchors(upstream_dir, anchors)
        errors.extend(anchor_errors)

    if errors:
        for err in errors:
            print(err, file=sys.stderr)
        return 1

    if args.check_only:
        print(
            f"Drift gate passed ({len(anchors)} Hook Anchors verified, zero Drift) [check-only]"
        )
        return 0

    apply_injection(upstream_dir, anchors, file_cache)
    version_tag = f"-cn.{cn_rev}" if cn_rev else "-cn"
    print(
        f"Injection complete ({len(anchors)} Hook Anchors applied, version suffix {version_tag})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
