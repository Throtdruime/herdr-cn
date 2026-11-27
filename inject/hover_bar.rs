use super::*;
use crate::hover_cn::{self, FrameHoverOutput, HoverEngine, MatchZone, ScreenFrame};
use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

pub(super) struct ClientHoverBar {
    pub(super) engine: HoverEngine,
    pub(super) mouse_pos: Option<(u16, u16)>,
    cached_frame: Option<ScreenFrame>,
    priority: hover_cn::HoverPriorityState,
    last_rendered_text: String,
    last_rendered_underline: Option<hover_cn::HitSpan>,
    transient_notice: Option<String>,
}

impl ClientHoverBar {
    pub(super) fn new(engine: HoverEngine) -> Self {
        Self {
            engine,
            mouse_pos: None,
            cached_frame: None,
            priority: hover_cn::HoverPriorityState::new(),
            last_rendered_text: String::new(),
            last_rendered_underline: None,
            transient_notice: None,
        }
    }

    pub(super) fn reserved_rows(&self, total_rows: u16) -> u16 {
        reserved_rows_for_engine(&self.engine, total_rows)
    }

    fn override_output(&self, cols: u16) -> Option<FrameHoverOutput> {
        let bar_height = self.engine.bar_height();
        if bar_height == 0 {
            return Some(FrameHoverOutput::idle(0, String::new()));
        }
        self.transient_notice.as_deref().map(|notice| {
            FrameHoverOutput::idle(
                bar_height,
                hover_cn::truncate_to_cols(notice, usize::from(cols)),
            )
        })
    }

    fn evaluate_current(&mut self, cols: u16) -> FrameHoverOutput {
        if let Some(out) = self.override_output(cols) {
            return out;
        }
        match self.cached_frame.as_ref() {
            Some(frame) => self
                .priority
                .evaluate(&self.engine, frame, self.mouse_pos, cols),
            None => {
                let empty = ScreenFrame::new(cols, 0);
                self.priority
                    .evaluate(&self.engine, &empty, self.mouse_pos, cols)
            }
        }
    }

    fn preview_on_frame(&self, frame: &ScreenFrame, cols: u16) -> FrameHoverOutput {
        if let Some(out) = self.override_output(cols) {
            return out;
        }
        self.priority
            .preview(&self.engine, frame, self.mouse_pos, cols)
    }

    fn differs_from_rendered(&self, output: &FrameHoverOutput) -> bool {
        output.bar_text != self.last_rendered_text
            || output.underline_span != self.last_rendered_underline
    }

    fn evaluate_and_needs_repaint(&mut self, cols: u16) -> bool {
        let next = self.evaluate_current(cols);
        self.differs_from_rendered(&next)
    }
}

fn reserved_rows_for_engine(engine: &HoverEngine, total_rows: u16) -> u16 {
    let bar_height = engine.bar_height();
    if bar_height > 0 && total_rows > bar_height {
        bar_height
    } else {
        0
    }
}

impl ClientShellConfig {
    pub(crate) fn with_hover_cn(mut self, engine: HoverEngine) -> Self {
        self.hover_cn = Some(engine);
        self
    }

    pub(crate) fn with_hover_cn_default(self) -> Self {
        self.with_hover_cn(HoverEngine::load_default())
    }

    pub(super) fn hover_cn_reserved_rows(&self, total_rows: u16) -> u16 {
        self.hover_cn
            .as_ref()
            .map_or(0, |engine| reserved_rows_for_engine(engine, total_rows))
    }
}

impl ClientShellState {
    pub(super) fn hover_bar_reserved_rows(&self, total_rows: u16) -> u16 {
        self.hover_bar
            .as_ref()
            .map_or(0, |bar| bar.reserved_rows(total_rows))
    }

    pub(super) fn clear_hover_bar_pointer(&mut self) -> bool {
        let Some(bar) = self.hover_bar.as_mut() else {
            return false;
        };
        if bar.mouse_pos.take().is_none() {
            return false;
        }
        let cols = self
            .last_composed_size
            .map_or(0, |(cols, _)| cols);
        if bar.engine.bar_height() == 0 || cols == 0 {
            return false;
        }
        bar.evaluate_and_needs_repaint(cols)
    }

    pub(super) fn update_hover_bar_mouse(
        &mut self,
        mouse: MouseEvent,
        outcome: &mut ClientShellInput,
    ) {
        let Some(bar) = self.hover_bar.as_mut() else {
            return;
        };
        let pos = (mouse.column, mouse.row);
        let moved = bar.mouse_pos != Some(pos);
        bar.mouse_pos = Some(pos);
        if moved {
            bar.transient_notice = None;
        }
        if bar.engine.bar_height() == 0 || mouse.kind != MouseEventKind::Moved {
            return;
        }
        let Some((cols, _)) = self.last_composed_size else {
            return;
        };
        if cols == 0 {
            return;
        }
        if bar.evaluate_and_needs_repaint(cols) {
            outcome.repaint = true;
        }
    }

    pub(super) fn handle_hover_bar_prefix_key(
        &mut self,
        key: &crate::input::TerminalKey,
        outcome: &mut ClientShellInput,
    ) -> bool {
        let Some(token) = prefix_key_token(key) else {
            return false;
        };
        let (is_toggle, is_sync) = {
            let Some(bar) = self.hover_bar.as_ref() else {
                return false;
            };
            (
                bar.engine.matches_toggle_key(&token),
                bar.engine.matches_sync_key(&token),
            )
        };

        if is_toggle {
            let prev_height = self
                .hover_bar
                .as_ref()
                .map_or(0, |bar| bar.engine.bar_height());
            let cycle_res = self
                .hover_bar
                .as_mut()
                .map(|bar| {
                    bar.transient_notice = None;
                    bar.engine.cycle_mode()
                });
            match cycle_res {
                Some(Ok(next_mode)) => {
                    if prev_height != next_mode.bar_height() {
                        self.invalidate_pane_surface();
                        outcome.resize = true;
                    }
                }
                Some(Err(err)) => {
                    self.set_endpoint_error(format!("herdr-cn: {err}"));
                }
                None => {}
            }
            outcome.repaint = true;
            return true;
        }

        if is_sync {
            let sync_res = self
                .hover_bar
                .as_mut()
                .map(|bar| bar.engine.sync_dictionaries());
            match sync_res {
                Some(Ok(report)) => {
                    if let Some(bar) = self.hover_bar.as_mut() {
                        bar.transient_notice = Some(format!(
                            "词典已同步：{} 个文件（{} 条释义）",
                            report.synced_files.len(),
                            report.entry_count
                        ));
                    }
                }
                Some(Err(err)) => {
                    self.set_endpoint_error(err);
                }
                None => {}
            }
            outcome.repaint = true;
            return true;
        }

        false
    }

    pub(super) fn hover_bar_blocks_patch(
        &self,
        patch: &crate::protocol::PaneSurfacePatch,
    ) -> bool {
        let Some(bar) = self.hover_bar.as_ref() else {
            return false;
        };
        if bar.engine.bar_height() == 0 {
            return false;
        }
        let Some((cols, rows)) = self.last_composed_size else {
            return false;
        };
        if cols == 0 {
            return false;
        }
        let pane_area = self.layout(cols, rows).pane_surface;

        if let Some(span) = bar.last_rendered_underline {
            let touches_underlined = patch.rows.iter().any(|row| {
                let screen_y = pane_area.y.saturating_add(row.y);
                if screen_y != span.row {
                    return false;
                }
                if row.cells.is_empty() {
                    return true;
                }
                let screen_x = pane_area.x.saturating_add(row.x);
                let row_end_x =
                    screen_x.saturating_add(row.cells.len().min(u16::MAX as usize) as u16);
                screen_x < span.end_col && row_end_x > span.start_col
            });
            if touches_underlined {
                return true;
            }
        }

        let hovered_row = bar.mouse_pos.map(|(_, row)| row);
        let touches_hovered = hovered_row.is_some_and(|hr| {
            patch
                .rows
                .iter()
                .any(|row| pane_area.y.saturating_add(row.y) == hr)
        });

        let touches_focused_agent = bar.engine.mode().agent_enabled
            && bar.cached_frame.as_ref().is_some_and(|screen| {
                screen.focused_agent_rect().is_some_and(|focused_rect| {
                    patch.rows.iter().any(|row| {
                        let screen_y = pane_area.y.saturating_add(row.y);
                        let screen_x = pane_area.x.saturating_add(row.x);
                        let row_end_x = screen_x
                            .saturating_add(row.cells.len().min(u16::MAX as usize) as u16);
                        focused_rect.intersects_row_span(screen_y, screen_x, row_end_x)
                    })
                })
            });

        if !touches_hovered && !touches_focused_agent {
            return false;
        }

        let Some(cached) = bar.cached_frame.as_ref() else {
            return touches_hovered;
        };
        let mut preview_frame = cached.clone();
        apply_patch_rows_to_screen(&mut preview_frame, pane_area, patch);
        let next = bar.preview_on_frame(&preview_frame, cols);
        bar.differs_from_rendered(&next)
    }

    pub(super) fn apply_hover_bar_surface_patch(
        &mut self,
        pane_area: Rect,
        patch: &crate::protocol::PaneSurfacePatch,
    ) {
        let Some(bar) = self.hover_bar.as_mut() else {
            return;
        };
        let Some(screen) = bar.cached_frame.as_mut() else {
            return;
        };
        apply_patch_rows_to_screen(screen, pane_area, patch);
        if let Some((cols, _)) = self.last_composed_size {
            if cols > 0 {
                let _ = bar.evaluate_current(cols);
            }
        }
    }

    pub(super) fn render_hover_bar_unavailable(&mut self, frame: &mut FrameData, total_rows: u16) {
        self.render_hover_bar_inner(frame, total_rows, None, None, false, None);
    }

    pub(super) fn render_hover_bar(
        &mut self,
        frame: &mut FrameData,
        total_rows: u16,
        mode_bar: Option<Rect>,
        overlay_area: Option<Rect>,
        occlusion: &mut crate::kitty_graphics::surface::Occlusion,
    ) {
        self.render_hover_bar_inner(
            frame,
            total_rows,
            mode_bar,
            overlay_area,
            true,
            Some(occlusion),
        );
    }

    fn render_hover_bar_inner(
        &mut self,
        frame: &mut FrameData,
        total_rows: u16,
        mode_bar: Option<Rect>,
        overlay_area: Option<Rect>,
        include_panes: bool,
        mut occlusion: Option<&mut crate::kitty_graphics::surface::Occlusion>,
    ) {
        let cols = frame.width;
        let reserved = self.hover_bar_reserved_rows(total_rows);
        if reserved == 0 || cols == 0 {
            if let Some(bar) = self.hover_bar.as_mut() {
                bar.cached_frame = None;
                bar.priority.reset();
                bar.last_rendered_text.clear();
                bar.last_rendered_underline = None;
            }
            return;
        }

        let content_rows = total_rows.saturating_sub(reserved).min(frame.height);
        let screen = if include_panes {
            build_screen_frame(
                frame,
                content_rows,
                &self.hits.panes,
                self.hits.popup.as_ref(),
                self.snapshot.as_deref(),
                mode_bar,
                self.hits.notification_toast,
                overlay_area,
            )
        } else {
            build_screen_frame(
                frame,
                content_rows,
                &[],
                None,
                None,
                mode_bar,
                self.hits.notification_toast,
                overlay_area,
            )
        };

        if frame.height < total_rows {
            let missing_rows = usize::from(total_rows - frame.height);
            let extra_cells = missing_rows.saturating_mul(usize::from(cols));
            frame.cells.resize(
                frame.cells.len() + extra_cells,
                crate::protocol::CellData::from_ratatui_cell(&ratatui::buffer::Cell::EMPTY),
            );
            frame.height = total_rows;
        }

        let bar_y = total_rows - 1;
        let palette = &self.config.palette;
        if let Some(bar) = self.hover_bar.as_mut() {
            bar.cached_frame = Some(screen);
            let output = bar.evaluate_current(cols);
            bar.last_rendered_text = output.bar_text.clone();
            bar.last_rendered_underline = output.underline_span;
            if let Some(span) = output.underline_span {
                apply_hover_underline(frame, span, content_rows, occlusion.as_deref_mut());
            }
            paint_hover_bar_row(
                frame,
                bar_y,
                &output,
                !bar.engine.has_dictionaries(),
                palette,
            );
            if let Some(occ) = occlusion {
                occ.cover(Rect::new(0, bar_y, cols, 1));
            }
        }
    }
}

fn apply_hover_underline(
    frame: &mut FrameData,
    span: hover_cn::HitSpan,
    content_rows: u16,
    occlusion: Option<&mut crate::kitty_graphics::surface::Occlusion>,
) {
    if span.row >= content_rows || span.row >= frame.height || frame.width == 0 {
        return;
    }
    let start_col = span.start_col.min(frame.width);
    let end_col = span.end_col.min(frame.width);
    if start_col >= end_col {
        return;
    }
    if let Some(occ) = occlusion {
        occ.cover(
            Rect::new(start_col, span.row, end_col - start_col, 1)
                .intersection(Rect::new(0, 0, frame.width, content_rows)),
        );
    }
    let row_start = usize::from(span.row) * usize::from(frame.width);
    for col in start_col..end_col {
        if let Some(cell) = frame.cells.get_mut(row_start + usize::from(col)) {
            cell.modifier |= Modifier::UNDERLINED.bits();
        }
    }
}

fn packed_color_to_cell_color(val: u32) -> hover_cn::CellColor {
    match val >> 24 {
        0x00 => match val & 0xFF {
            0x00 => hover_cn::CellColor::Default,
            1..=16 => hover_cn::CellColor::Indexed(((val & 0xFF) - 1) as u8),
            _ => hover_cn::CellColor::Default,
        },
        0x01 => hover_cn::CellColor::Indexed((val & 0xFF) as u8),
        0x02 => hover_cn::CellColor::Rgb(
            ((val >> 16) & 0xFF) as u8,
            ((val >> 8) & 0xFF) as u8,
            (val & 0xFF) as u8,
        ),
        _ => hover_cn::CellColor::Default,
    }
}

fn cell_data_to_style(cell: &crate::protocol::CellData) -> hover_cn::CellStyle {
    let mut mods = 0u16;
    let raw = Modifier::from_bits_truncate(cell.modifier & !0xF000);
    if raw.contains(Modifier::BOLD) {
        mods |= hover_cn::CellStyle::BOLD;
    }
    if raw.contains(Modifier::DIM) {
        mods |= hover_cn::CellStyle::DIM;
    }
    if raw.contains(Modifier::ITALIC) {
        mods |= hover_cn::CellStyle::ITALIC;
    }
    if raw.contains(Modifier::UNDERLINED) {
        mods |= hover_cn::CellStyle::UNDERLINED;
    }
    if raw.contains(Modifier::REVERSED) {
        mods |= hover_cn::CellStyle::REVERSED;
    }
    hover_cn::CellStyle::new(
        packed_color_to_cell_color(cell.fg),
        packed_color_to_cell_color(cell.bg),
        mods,
    )
}

fn apply_patch_rows_to_screen(
    screen: &mut ScreenFrame,
    pane_area: Rect,
    patch: &crate::protocol::PaneSurfacePatch,
) {
    for row in &patch.rows {
        let screen_y = pane_area.y.saturating_add(row.y);
        if screen_y >= screen.rows() {
            continue;
        }
        let screen_x = pane_area.x.saturating_add(row.x);
        write_cells_to_screen_row(screen, screen_y, screen_x, &row.cells);
    }
}

fn write_cells_to_screen_row(
    screen: &mut ScreenFrame,
    row: u16,
    start_col: u16,
    cells: &[crate::protocol::CellData],
) {
    let mut offset = 0usize;
    while offset < cells.len() {
        let col = start_col.saturating_add(offset as u16);
        if col >= screen.cols() {
            break;
        }
        let cell = &cells[offset];
        let style = cell_data_to_style(cell);
        if cell.skip {
            screen.set_cell_styled(row, col, ' ', true, style);
            offset += 1;
            continue;
        }
        let ch = cell.symbol.chars().next().unwrap_or(' ');
        screen.set_cell_styled(row, col, ch, false, style);
        if hover_cn::char_display_cols(ch) == 2
            && offset + 1 < cells.len()
            && col + 1 < screen.cols()
        {
            let next_cell = &cells[offset + 1];
            if next_cell.skip || next_cell.symbol.is_empty() || next_cell.symbol == " " {
                screen.set_cell_styled(row, col + 1, ' ', true, style);
                offset += 2;
                continue;
            }
        }
        offset += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn build_screen_frame(
    frame: &FrameData,
    content_rows: u16,
    panes: &[PaneHit],
    popup: Option<&PaneHit>,
    snapshot: Option<&ClientShellSnapshot>,
    mode_bar: Option<Rect>,
    toast_rect: Rect,
    overlay_area: Option<Rect>,
) -> ScreenFrame {
    let cols = frame.width;
    let clamped_rows = content_rows.min(frame.height);
    let mut screen = ScreenFrame::new(cols, clamped_rows);

    for r in 0..clamped_rows {
        let row_start = usize::from(r) * usize::from(cols);
        let row_end = (row_start + usize::from(cols)).min(frame.cells.len());
        if row_start < row_end {
            write_cells_to_screen_row(&mut screen, r, 0, &frame.cells[row_start..row_end]);
        }
    }

    let bounds = Rect::new(0, 0, cols, clamped_rows);
    let focused_pane_id = if popup.is_some() {
        None
    } else {
        snapshot.and_then(|snap| snap.focused_pane_id.as_deref())
    };
    for pane_hit in panes {
        let clipped = pane_hit.inner_rect.intersection(bounds);
        if clipped.is_empty() {
            continue;
        }
        let zone = resolve_pane_zone(snapshot, &pane_hit.pane_id);
        if focused_pane_id == Some(pane_hit.pane_id.as_str()) {
            screen.add_focused_zone(to_hover_rect(clipped), zone);
        } else {
            screen.add_zone(to_hover_rect(clipped), zone);
        }
    }

    if let Some(popup_hit) = popup {
        let clipped = popup_hit.inner_rect.intersection(bounds);
        if !clipped.is_empty() {
            let zone = resolve_pane_zone(snapshot, &popup_hit.pane_id);
            screen.add_focused_zone(to_hover_rect(clipped), zone);
        }
    }

    if let Some(bar) = mode_bar {
        let clipped = bar.intersection(bounds);
        if !clipped.is_empty() {
            screen.add_zone(to_hover_rect(clipped), MatchZone::host());
        }
    }

    let clipped_toast = toast_rect.intersection(bounds);
    if !clipped_toast.is_empty() {
        screen.add_zone(to_hover_rect(clipped_toast), MatchZone::host());
    }

    if let Some(area) = overlay_area {
        let clipped = area.intersection(bounds);
        if !clipped.is_empty() {
            screen.add_zone(to_hover_rect(clipped), MatchZone::host());
        }
    }

    screen
}

fn resolve_pane_zone(snapshot: Option<&ClientShellSnapshot>, pane_id: &str) -> MatchZone {
    let raw_agent = snapshot.and_then(|snap| {
        snap.agents
            .iter()
            .find(|agent| agent.pane_id == pane_id)
            .and_then(|agent| agent.agent.as_deref().or(agent.display_agent.as_deref()))
    });
    match raw_agent {
        Some(raw) => {
            let canonical = crate::detect::parse_agent_label(raw)
                .map(crate::detect::agent_label)
                .unwrap_or(raw);
            MatchZone::agent(canonical)
        }
        None => MatchZone::unbound_pane(),
    }
}

fn to_hover_rect(rect: Rect) -> hover_cn::Rect {
    hover_cn::Rect::new(rect.x, rect.y, rect.width, rect.height)
}

fn paint_hover_bar_row(
    frame: &mut FrameData,
    bar_y: u16,
    output: &FrameHoverOutput,
    empty_dicts: bool,
    palette: &Palette,
) {
    let cols = frame.width;
    if cols == 0 || bar_y >= frame.height {
        return;
    }

    let bg = palette.sidebar_bg;
    let base_style = Style::default().fg(palette.overlay0).bg(bg);
    let mut row_buf = Buffer::empty(Rect::new(0, 0, cols, 1));
    row_buf.set_style(row_buf.area, base_style);

    let text = output.bar_text.as_str();
    if !text.is_empty() {
        if output.matched_key.is_some() {
            let mut x = 0u16;
            let sep = hover_cn::HOVER_BAR_SEPARATOR;
            let key_style = Style::default()
                .fg(palette.accent)
                .bg(bg)
                .add_modifier(Modifier::BOLD);
            let zh_style = Style::default()
                .fg(palette.text)
                .bg(bg)
                .add_modifier(Modifier::BOLD);
            let detail_style = Style::default().fg(palette.text).bg(bg);
            let sep_style = Style::default().fg(palette.overlay0).bg(bg);

            for (idx, part) in text.split(sep).enumerate() {
                if idx > 0 {
                    x = write_row_segment(&mut row_buf, x, cols, sep, sep_style);
                }
                let style = match idx {
                    0 => key_style,
                    1 => zh_style,
                    _ => detail_style,
                };
                x = write_row_segment(&mut row_buf, x, cols, part, style);
            }
        } else {
            let style = if empty_dicts {
                Style::default().fg(palette.yellow).bg(bg)
            } else {
                base_style
            };
            let _ = write_row_segment(&mut row_buf, 0, cols, text, style);
        }
    }

    let start = usize::from(bar_y) * usize::from(cols);
    for col in 0..cols {
        if let Some(target) = frame.cells.get_mut(start + usize::from(col)) {
            *target = crate::protocol::CellData::from_ratatui_cell(&row_buf[(col, 0)]);
        }
    }
    if frame
        .cursor
        .as_ref()
        .is_some_and(|cursor| cursor.y == bar_y)
    {
        frame.cursor = None;
    }
}

fn write_row_segment(buffer: &mut Buffer, x: u16, cols: u16, text: &str, style: Style) -> u16 {
    if x >= cols || text.is_empty() {
        return x;
    }
    let remaining = cols - x;
    buffer.set_stringn(x, 0, text, usize::from(remaining), style);
    let width = u16::try_from(hover_cn::display_width(text))
        .unwrap_or(u16::MAX)
        .min(remaining);
    x.saturating_add(width)
}

fn prefix_key_token(key: &crate::input::TerminalKey) -> Option<String> {
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        return None;
    }
    let ch = match key.code {
        KeyCode::Char(c) => c,
        _ => return None,
    };
    if key.modifiers.contains(KeyModifiers::SHIFT) && ch.is_ascii_lowercase() {
        Some(ch.to_ascii_uppercase().to_string())
    } else {
        Some(ch.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::schema::AgentStatus;
    use crate::input::TerminalKey;
    use crate::protocol::{
        ClientShellAgent, ClientShellPane, ClientShellTab, PaneSurfacePane, SurfaceRect,
    };
    use crate::raw_input::RawInputEvent;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "herdr_cn_client_{prefix}_{}_{}",
                std::process::id(),
                nanos
            ));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn write_test_dicts(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("host.toml"),
            r#"
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "spaces"
zh = "工作区列表栏"
detail = "展示当前会话下的全部工作区与分支状态"
usage = "prefix+w 快速切换"

[[entries]]
en = "keybinds"
zh = "快捷键帮助页"

[[entries]]
en = "PREFIX"
zh = "前缀命令模式"
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("agy.toml"),
            r#"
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
detail = "将早期对话归纳为摘要以释放上下文空间"
usage = "/compact"

[[entries]]
en = "/help"
en_desc_prefix = "Show available commands"
zh = "查看帮助列表"
"#,
        )
        .unwrap();
    }

    fn test_snapshot(agent_name: Option<&str>) -> ClientShellSnapshot {
        ClientShellSnapshot {
            boot_id: "boot-cn".into(),
            revision: 1,
            config_diagnostic: None,
            product_announcement: None,
            update_available: None,
            update_install_command: "herdr update".into(),
            server_keybindings_toml: None,
            latest_release_notes_available: false,
            integration_updates_available: false,
            worktree_directory: "/tmp/wt".into(),
            release_notes: None,
            focused_workspace_id: Some("ws_1".into()),
            focused_tab_id: Some("tab_1".into()),
            focused_pane_id: Some("pane_1".into()),
            tab_bar_right: Vec::new(),
            tab_bar_right_separator: " ".into(),
            agent_view_label: None,
            agent_order: Vec::new(),
            workspaces: vec![ClientShellWorkspace {
                workspace_id: "ws_1".into(),
                active_tab_id: "tab_1".into(),
                new_workspace_cwd: "/repo".into(),
                number: 1,
                label: "demo".into(),
                custom_label: false,
                branch: Some("main".into()),
                git_ahead_behind: None,
                tokens: Vec::new(),
                worktree: None,
                focused: true,
                agent_status: AgentStatus::Idle,
            }],
            tabs: vec![ClientShellTab {
                tab_id: "tab_1".into(),
                workspace_id: "ws_1".into(),
                number: 1,
                label: "1".into(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: AgentStatus::Idle,
            }],
            panes: vec![ClientShellPane {
                pane_id: "pane_1".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                label: None,
                cwd: Some("/repo".into()),
                foreground_cwd: Some("/repo".into()),
                focused: true,
                right_click_passthrough: false,
            }],
            agents: agent_name
                .map(|agent| {
                    vec![ClientShellAgent {
                        pane_id: "pane_1".into(),
                        workspace_id: "ws_1".into(),
                        tab_id: "tab_1".into(),
                        name: Some(agent.into()),
                        display_agent: Some(agent.into()),
                        agent: Some(agent.into()),
                        title: None,
                        terminal_title: None,
                        terminal_title_stripped: None,
                        agent_status: AgentStatus::Idle,
                        state_change_seq: 1,
                        state_labels: Vec::new(),
                        tokens: Vec::new(),
                        focused: true,
                    }]
                })
                .unwrap_or_default(),
            commands: Vec::new(),
        }
    }

    fn test_surface(lines: &[&str]) -> PaneSurfaceFrame {
        let surface_buffer = Buffer::with_lines(lines.iter().copied());
        let width = surface_buffer.area.width;
        let height = surface_buffer.area.height;
        PaneSurfaceFrame {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            surface_revision: 1,
            frame: FrameData::from_ratatui_buffer_with_hyperlinks(&surface_buffer, None, &[]),
            panes: vec![PaneSurfacePane {
                pane_id: "pane_1".into(),
                content_revision: 0,
                rect: SurfaceRect {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                inner_rect: SurfaceRect {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                scrollbar_rect: None,
                scroll: None,
                focused: true,
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                alternate_screen_active: false,
                pixel_width: 0,
                pixel_height: 0,
            }],
            splits: Vec::new(),
            popup: None,
            graphics: crate::protocol::SurfaceGraphicsScene::default(),
        }
    }

    fn row_text(frame: &FrameData, row: u16) -> String {
        let width = usize::from(frame.width);
        let start = usize::from(row) * width;
        let mut out = String::new();
        let mut to_skip = 0usize;
        for cell in &frame.cells[start..start + width] {
            if to_skip > 0 {
                to_skip -= 1;
                continue;
            }
            if cell.skip {
                continue;
            }
            out.push_str(cell.symbol.as_str());
            to_skip = hover_cn::display_width(cell.symbol.as_str()).saturating_sub(1);
        }
        out
    }

    #[test]
    fn hover_bar_reserves_bottom_row_renders_matches_and_returns_height_when_disabled() {
        let tmp = TempDir::new("layout_and_render");
        let cfg_path = tmp.path.join(hover_cn::CONFIG_FILENAME);
        let dict_dir = tmp.path.join("dicts");
        write_test_dicts(&dict_dir);

        let engine = HoverEngine::new(cfg_path.clone(), dict_dir);
        let shell_config = ClientShellConfig::from_config(&Config::default()).with_hover_cn(engine);

        // Initial surface size before ClientShellState::new matches state.surface_size (reserves 1 row)
        let initial = shell_config.initial_surface_size(110, 24);
        let mut state = ClientShellState::new(shell_config);
        assert_eq!(initial, state.surface_size(110, 24));
        let active_layout = state.layout(110, 24);
        // Desktop top tab bar: tab_bar = row 0, pane_surface = rows 1..23 (height 22), Hover Bar = row 23
        assert_eq!(active_layout.sidebar.height, 23);
        assert_eq!(active_layout.pane_surface.height, 22);

        state.set_snapshot(Box::new(test_snapshot(Some("agy"))));
        state.set_pane_surface(test_surface(&[
            "  > /",
            "  /compact    Compact conversation history",
            "  plain text line",
        ]));

        // Initial frame shows idle Hover Mode status on bottom row 23 (no indicator selected)
        let idle = state.compose(110, 24).expect("idle frame");
        assert!(
            row_text(&idle.frame, 23).contains("悬停译文：宿主+代理"),
            "bottom row: {:?}",
            row_text(&idle.frame, 23)
        );

        // Move mouse onto Host sidebar "spaces" header
        let sidebar_row0 = row_text(&idle.frame, 0);
        let spaces_col = sidebar_row0.find("spaces").expect("sidebar spaces header") as u16;
        let move_host = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: spaces_col + 1,
            row: 0,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_host.repaint);
        let host_frame = state.compose(110, 24).expect("host hover frame");
        assert!(
            row_text(&host_frame.frame, 23).contains("[spaces] ｜ 工作区列表栏"),
            "host bar: {:?}",
            row_text(&host_frame.frame, 23)
        );

        // Move mouse onto agy pane `/compact` completion menu row (inside description columns!)
        let pane_rect = state.hits.panes[0].inner_rect;
        let move_agent = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 20,
            row: pane_rect.y + 1,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_agent.repaint);
        let agent_frame = state.compose(110, 24).expect("agent hover frame");
        assert!(
            row_text(&agent_frame.frame, 23).contains("[/compact] ｜ 压缩对话上下文"),
            "agent bar: {:?}",
            row_text(&agent_frame.frame, 23)
        );

        // Fast-path PaneSurfacePatch on a non-hovered row MUST keep cached_frame fresh so hovering
        // newly rendered slash commands immediately hits without waiting for another full compose.
        let patched_buf = Buffer::with_lines(["  /help       Show available commands"]);
        let patched_cells: Vec<_> = (0..patched_buf.area.width)
            .map(|c| crate::protocol::CellData::from_ratatui_cell(&patched_buf[(c, 0)]))
            .collect();
        let pane_desc = state
            .pane_surface
            .as_ref()
            .expect("surface")
            .panes[0]
            .clone();
        let non_hover_patch = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 1,
            surface_revision: 2,
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 0,
                y: 2,
                cells: patched_cells,
            }],
            panes: vec![pane_desc],
            cursor: None,
        };
        assert!(!state.hover_bar_blocks_patch(&non_hover_patch));
        let hover_patch = crate::protocol::PaneSurfacePatch {
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 0,
                y: 1,
                cells: Vec::new(),
            }],
            ..non_hover_patch.clone()
        };
        assert!(state.hover_bar_blocks_patch(&hover_patch));
        assert!(matches!(
            state.apply_pane_surface_patch(non_hover_patch),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(Some(_))
        ));
        let move_patched = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 18,
            row: pane_rect.y + 2,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(
            move_patched.repaint,
            "hovering a fast-path patched row must trigger repaint"
        );
        let patched_frame = state.compose(110, 24).expect("patched hover frame");
        assert!(
            row_text(&patched_frame.frame, 23).contains("[/help] ｜ 查看帮助列表"),
            "patched bar: {:?}",
            row_text(&patched_frame.frame, 23)
        );

        // Mode bar rendered inside pane_surface (e.g. PREFIX mode) MUST resolve in Host Match Zone
        let prefix = || RawInputEvent::Key(TerminalKey::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        let _ = state.handle_raw_events(vec![prefix()]);
        let prefix_frame = state.compose(110, 24).expect("prefix mode frame");
        let mode_bar_y = active_layout.pane_surface.y + active_layout.pane_surface.height - 1;
        let mode_bar_text = row_text(&prefix_frame.frame, mode_bar_y);
        let prefix_col = mode_bar_text
            .find("PREFIX")
            .expect("PREFIX badge on mode bar") as u16;
        let move_mode_bar = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: prefix_col + 1,
            row: mode_bar_y,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_mode_bar.repaint);
        let mode_bar_hover = state.compose(110, 24).expect("mode bar hover frame");
        assert!(
            row_text(&mode_bar_hover.frame, 23).contains("[PREFIX] ｜ 前缀命令模式"),
            "mode bar hover: {:?}",
            row_text(&mode_bar_hover.frame, 23)
        );
        // Exit PREFIX mode via Esc before cycling Hover Mode
        let _ = state.handle_raw_events(vec![RawInputEvent::Key(TerminalKey::new(
            KeyCode::Esc,
            KeyModifiers::empty(),
        ))]);

        // Cycle prefix+t three times: all_enabled -> host_only -> agent_only -> all_disabled
        let toggle = || RawInputEvent::Key(TerminalKey::new(KeyCode::Char('t'), KeyModifiers::empty()));

        let out1 = state.handle_raw_events(vec![prefix(), toggle()]);
        assert!(!out1.resize);
        let out2 = state.handle_raw_events(vec![prefix(), toggle()]);
        assert!(!out2.resize);
        let out3 = state.handle_raw_events(vec![prefix(), toggle()]);
        // Transition 1 -> 0 MUST trigger resize and return full height to sidebar + pane_surface
        assert!(out3.resize);
        assert!(out3.repaint);
        let collapsed_layout = state.layout(110, 24);
        assert_eq!(collapsed_layout.sidebar.height, 24);
        assert_eq!(collapsed_layout.pane_surface.height, 23);

        // Verify persisted to isolated herdr-cn.toml
        let persisted = hover_cn::HoverConfig::load(&cfg_path);
        assert_eq!(persisted.mode(), hover_cn::HoverMode::all_disabled());

        // Cycle once more -> returns to all_enabled and reserves 1 row again
        let out4 = state.handle_raw_events(vec![prefix(), toggle()]);
        assert!(out4.resize);
        assert_eq!(state.layout(110, 24).pane_surface.height, 22);
    }

    #[test]
    fn cn_version_identity_and_self_update_interception_are_active() {
        let ver = crate::build_info::version();
        assert!(
            ver.contains("-cn"),
            "expected -cn suffix in build_info::version(), got: {ver}"
        );

        let err = crate::update::self_update(crate::update::SelfUpdateOptions::default())
            .expect_err("self_update must be blocked in herdr-cn");
        assert!(
            err.starts_with("self-update is disabled"),
            "unexpected self_update error: {err}"
        );
        assert!(err.contains(hover_cn::CN_REPO_RELEASES_URL));
    }

    fn is_underlined(frame: &FrameData, row: u16, col: u16) -> bool {
        let idx = usize::from(row) * usize::from(frame.width) + usize::from(col);
        (frame.cells[idx].modifier & Modifier::UNDERLINED.bits()) != 0
    }

    fn underlined_cols(frame: &FrameData, row: u16) -> Vec<u16> {
        (0..frame.width)
            .filter(|&col| is_underlined(frame, row, col))
            .collect()
    }

    #[test]
    fn hover_underline_marks_exact_token_and_clears_on_leave_focus_lost_mode_toggle_and_patch() {
        let tmp = TempDir::new("hover_underline");
        let cfg_path = tmp.path.join(hover_cn::CONFIG_FILENAME);
        let dict_dir = tmp.path.join("dicts");
        write_test_dicts(&dict_dir);

        let engine = HoverEngine::new(cfg_path, dict_dir);
        let shell_config = ClientShellConfig::from_config(&Config::default()).with_hover_cn(engine);
        let mut state = ClientShellState::new(shell_config);

        state.set_snapshot(Box::new(test_snapshot(Some("agy"))));
        state.set_pane_surface(test_surface(&[
            "  chat prose mentioning /compact in history",
            "  > /compact",
            "  /compact    Compact conversation history",
            "  /help       Show available commands",
        ]));

        let idle = state.compose(110, 24).expect("idle frame");
        let sidebar_row0 = row_text(&idle.frame, 0);
        let spaces_col = sidebar_row0.find("spaces").expect("sidebar spaces header") as u16;
        let orig_spaces_fgs: Vec<u32> = (spaces_col..spaces_col + 6)
            .map(|c| idle.frame.cells[usize::from(c)].fg)
            .collect();
        assert!(underlined_cols(&idle.frame, 0).is_empty());

        // 1. Hovering host UI word "spaces" underlines ONLY "spaces" cells and preserves fg colors
        let move_host = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: spaces_col + 1,
            row: 0,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_host.repaint);
        let host_frame = state.compose(110, 24).expect("host hover frame");
        assert_eq!(
            underlined_cols(&host_frame.frame, 0),
            (spaces_col..spaces_col + 6).collect::<Vec<_>>()
        );
        let hovered_spaces_fgs: Vec<u32> = (spaces_col..spaces_col + 6)
            .map(|c| host_frame.frame.cells[usize::from(c)].fg)
            .collect();
        assert_eq!(hovered_spaces_fgs, orig_spaces_fgs);

        // 2. Hovering slash menu row on the English description underlines ONLY "/compact"
        let pane_rect = state.hits.panes[0].inner_rect;
        let move_menu = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 20,
            row: pane_rect.y + 2,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_menu.repaint);
        let menu_frame = state.compose(110, 24).expect("menu hover frame");
        assert!(row_text(&menu_frame.frame, 23).contains("[/compact] ｜ 压缩对话上下文"));
        assert!(
            underlined_cols(&menu_frame.frame, 0).is_empty(),
            "old host underline must be cleared"
        );
        let expected_menu_cmd_cols: Vec<u16> = (pane_rect.x + 2..pane_rect.x + 10).collect();
        assert_eq!(
            underlined_cols(&menu_frame.frame, pane_rect.y + 2),
            expected_menu_cmd_cols,
            "only /compact token should be underlined when hovering menu description"
        );

        // 3. Moving directly to the SAME token ("/compact") on the active Prompt Anchor input line
        //    (row +1: "  > /compact") keeps identical bar_text but MUST repaint and move underline.
        let expected_prompt_cmd_cols: Vec<u16> = (pane_rect.x + 4..pane_rect.x + 12).collect();
        let move_same_key = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 6,
            row: pane_rect.y + 1,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(
            move_same_key.repaint,
            "moving from menu /compact to active Prompt Anchor /compact must repaint to move underline"
        );
        let moved_frame = state.compose(110, 24).expect("moved same-key frame");
        assert!(underlined_cols(&moved_frame.frame, pane_rect.y + 2).is_empty());
        assert_eq!(
            underlined_cols(&moved_frame.frame, pane_rect.y + 1),
            expected_prompt_cmd_cols
        );

        // 4. Moving to chat prose `/compact` (row +0) MUST clear underline and NOT match
        let move_prose = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 26,
            row: pane_rect.y,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_prose.repaint);
        let prose_frame = state.compose(110, 24).expect("prose frame");
        assert!(underlined_cols(&prose_frame.frame, pane_rect.y).is_empty());
        assert!(underlined_cols(&prose_frame.frame, pane_rect.y + 1).is_empty());
        assert!(row_text(&prose_frame.frame, 23).contains("悬停译文：宿主+代理"));

        // 5. Partial surface patch touching the underlined menu row must block fast-path so full compose
        //    keeps underline when token remains and clears it cleanly when token disappears.
        let _ = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 20,
            row: pane_rect.y + 2,
            modifiers: KeyModifiers::empty(),
        })]);
        let before_patch = state.compose(110, 24).expect("before patch frame");
        assert_eq!(
            underlined_cols(&before_patch.frame, pane_rect.y + 2),
            expected_menu_cmd_cols
        );

        let pane_desc = state
            .pane_surface
            .as_ref()
            .expect("surface")
            .panes[0]
            .clone();
        let still_compact_buf = Buffer::with_lines(["  /compact   Compact conversation history!"]);
        let still_compact_cells: Vec<_> = (0..still_compact_buf.area.width)
            .map(|c| crate::protocol::CellData::from_ratatui_cell(&still_compact_buf[(c, 0)]))
            .collect();
        let patch_same_row = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 1,
            surface_revision: 2,
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 0,
                y: 2,
                cells: still_compact_cells,
            }],
            panes: vec![pane_desc.clone()],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_same_row),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(None)
        ));
        let repainted_still = state.compose(110, 24).expect("repainted after patch");
        assert_eq!(
            underlined_cols(&repainted_still.frame, pane_rect.y + 2),
            expected_menu_cmd_cols,
            "underline must not be lost after patching the underlined row"
        );

        let cleared_buf = Buffer::with_lines(["  plain updated line without command      "]);
        let cleared_cells: Vec<_> = (0..cleared_buf.area.width)
            .map(|c| crate::protocol::CellData::from_ratatui_cell(&cleared_buf[(c, 0)]))
            .collect();
        let patch_clear_row = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 2,
            surface_revision: 3,
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 0,
                y: 2,
                cells: cleared_cells,
            }],
            panes: vec![pane_desc],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_clear_row),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(None)
        ));
        let repainted_cleared = state.compose(110, 24).expect("repainted after clear patch");
        assert!(
            underlined_cols(&repainted_cleared.frame, pane_rect.y + 2).is_empty(),
            "no stale underline may remain when patched row no longer matches"
        );

        // 6. Hover active Prompt Anchor `/compact` (row +1), then move onto blank row -> clears underline
        let _ = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 6,
            row: pane_rect.y + 1,
            modifiers: KeyModifiers::empty(),
        })]);
        let hovered_again = state.compose(110, 24).expect("re-hover frame");
        assert_eq!(
            underlined_cols(&hovered_again.frame, pane_rect.y + 1),
            expected_prompt_cmd_cols
        );

        let leave = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 5,
            row: pane_rect.y + 2,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(leave.repaint);
        let left_frame = state.compose(110, 24).expect("left frame");
        assert!(underlined_cols(&left_frame.frame, pane_rect.y + 1).is_empty());

        // 7. OuterFocusLost while hovering -> repaints and clears underline
        let _ = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 6,
            row: pane_rect.y + 1,
            modifiers: KeyModifiers::empty(),
        })]);
        let before_blur = state.compose(110, 24).expect("before blur");
        assert_eq!(
            underlined_cols(&before_blur.frame, pane_rect.y + 1),
            expected_prompt_cmd_cols
        );
        let blur = state.handle_raw_events(vec![RawInputEvent::OuterFocusLost]);
        assert!(blur.repaint);
        let blurred_frame = state.compose(110, 24).expect("blurred frame");
        assert!(underlined_cols(&blurred_frame.frame, pane_rect.y + 1).is_empty());

        // 8. Toggling HoverMode (all_enabled -> host_only) while hovering agent command clears underline
        let _ = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 6,
            row: pane_rect.y + 1,
            modifiers: KeyModifiers::empty(),
        })]);
        let before_toggle = state.compose(110, 24).expect("before toggle");
        assert_eq!(
            underlined_cols(&before_toggle.frame, pane_rect.y + 1),
            expected_prompt_cmd_cols
        );
        let prefix = RawInputEvent::Key(TerminalKey::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        let toggle = RawInputEvent::Key(TerminalKey::new(KeyCode::Char('t'), KeyModifiers::empty()));
        let toggled = state.handle_raw_events(vec![prefix, toggle]);
        assert!(toggled.repaint);
        let after_toggle = state.compose(110, 24).expect("after toggle");
        assert!(underlined_cols(&after_toggle.frame, pane_rect.y + 1).is_empty());
    }

    fn styled_surface_row_cells(text: &str, style: Style) -> Vec<crate::protocol::CellData> {
        let width = u16::try_from(text.chars().count()).unwrap_or(0).max(1);
        let mut buf = Buffer::empty(Rect::new(0, 0, width, 1));
        buf.set_string(0, 0, text, style);
        (0..width)
            .map(|c| crate::protocol::CellData::from_ratatui_cell(&buf[(c, 0)]))
            .collect()
    }

    #[test]
    fn menu_selection_priority_hover_fallback_and_surface_patch_integration() {
        let tmp = TempDir::new("menu_priority_and_patch");
        let cfg_path = tmp.path.join(hover_cn::CONFIG_FILENAME);
        let dict_dir = tmp.path.join("dicts");
        write_test_dicts(&dict_dir);

        let engine = HoverEngine::new(cfg_path, dict_dir);
        let shell_config = ClientShellConfig::from_config(&Config::default()).with_hover_cn(engine);
        let mut state = ClientShellState::new(shell_config);

        // Split-pane snapshot: pane_1 (focused agy) + pane_2 (unfocused agy)
        let mut snap = test_snapshot(Some("agy"));
        snap.panes.push(ClientShellPane {
            pane_id: "pane_2".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            label: None,
            cwd: Some("/repo".into()),
            foreground_cwd: Some("/repo".into()),
            focused: false,
            right_click_passthrough: false,
        });
        snap.agents.push(ClientShellAgent {
            pane_id: "pane_2".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            name: Some("agy".into()),
            display_agent: Some("agy".into()),
            agent: Some("agy".into()),
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Idle,
            state_change_seq: 1,
            state_labels: Vec::new(),
            tokens: Vec::new(),
            focused: false,
        });
        state.set_snapshot(Box::new(snap));

        // Build a 2-pane surface (80x8): pane_1 on left (0..45), pane_2 on right (45..80).
        // pane_1 has a real Prompt Anchor (`> /`) + agy slash menu selecting row 1 (`> /compact`).
        let normal = Style::default();
        let mut surface_buf = Buffer::empty(Rect::new(0, 0, 80, 8));
        surface_buf.set_string(0, 0, "  > /                                     ", normal);
        surface_buf.set_string(0, 1, "> /compact   Compact conversation history ", normal);
        surface_buf.set_string(0, 2, "  /help      Show available commands      ", normal);
        surface_buf.set_string(0, 3, "  /my-skill  Custom local workflow        ", normal);
        surface_buf.set_string(0, 5, "  plain output line                       ", normal);
        surface_buf.set_string(45, 0, "  unfocused pane output            ", normal);

        let pane1_desc = PaneSurfacePane {
            pane_id: "pane_1".into(),
            content_revision: 0,
            rect: SurfaceRect {
                x: 0,
                y: 0,
                width: 45,
                height: 8,
            },
            inner_rect: SurfaceRect {
                x: 0,
                y: 0,
                width: 45,
                height: 8,
            },
            scrollbar_rect: None,
            scroll: None,
            focused: true,
            mouse_reporting: false,
            sgr_pixel_mouse: false,
            alternate_screen_active: false,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pane2_desc = PaneSurfacePane {
            pane_id: "pane_2".into(),
            content_revision: 0,
            rect: SurfaceRect {
                x: 45,
                y: 0,
                width: 35,
                height: 8,
            },
            inner_rect: SurfaceRect {
                x: 45,
                y: 0,
                width: 35,
                height: 8,
            },
            scrollbar_rect: None,
            scroll: None,
            focused: false,
            mouse_reporting: false,
            sgr_pixel_mouse: false,
            alternate_screen_active: false,
            pixel_width: 0,
            pixel_height: 0,
        };
        state.set_pane_surface(PaneSurfaceFrame {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            surface_revision: 1,
            frame: FrameData::from_ratatui_buffer_with_hyperlinks(&surface_buf, None, &[]),
            panes: vec![pane1_desc.clone(), pane2_desc.clone()],
            splits: Vec::new(),
            popup: None,
            graphics: crate::protocol::SurfaceGraphicsScene::default(),
        });

        // 1. Default open menu without mouse movement -> shows /compact, NO underline anywhere
        let initial = state.compose(110, 24).expect("initial menu frame");
        assert!(
            row_text(&initial.frame, 23).contains("[/compact] ｜ 压缩对话上下文"),
            "initial bar: {:?}",
            row_text(&initial.frame, 23)
        );
        let pane_rect = state.hits.panes[0].inner_rect;
        assert!(underlined_cols(&initial.frame, pane_rect.y).is_empty());

        // 2. Move mouse onto host word "spaces" -> switches to mouse priority with Hover Underline
        let sidebar_row0 = row_text(&initial.frame, 0);
        let spaces_col = sidebar_row0.find("spaces").expect("sidebar spaces header") as u16;
        let move_host = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: spaces_col + 1,
            row: 0,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_host.repaint);
        let host_frame = state.compose(110, 24).expect("host hover frame");
        assert!(row_text(&host_frame.frame, 23).contains("[spaces] ｜ 工作区列表栏"));
        assert_eq!(
            underlined_cols(&host_frame.frame, 0),
            (spaces_col..spaces_col + 6).collect::<Vec<_>>()
        );

        // 3. Move mouse onto blank row and Skill row -> falls back to selected menu /compact, clears underline
        let move_blank = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 5,
            row: pane_rect.y + 5,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_blank.repaint);
        let blank_frame = state.compose(110, 24).expect("fallback from blank");
        assert!(row_text(&blank_frame.frame, 23).contains("[/compact] ｜ 压缩对话上下文"));
        assert!(underlined_cols(&blank_frame.frame, 0).is_empty());

        let move_skill = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: pane_rect.x + 5,
            row: pane_rect.y + 3,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(!move_skill.repaint);

        // 4. Move mouse back to "spaces" (underline active), then send PaneSurfacePatch on focused pane
        //    moving agy indicator from /compact (row 1) to /help (row 2) -> must block fast-path,
        //    switch Hover Bar to /help, and clear "spaces" underline!
        let _ = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: spaces_col + 1,
            row: 0,
            modifiers: KeyModifiers::empty(),
        })]);
        let before_patch = state.compose(110, 24).expect("hover spaces before patch");
        assert_eq!(
            underlined_cols(&before_patch.frame, 0),
            (spaces_col..spaces_col + 6).collect::<Vec<_>>()
        );

        let patch_select_help = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 1,
            surface_revision: 2,
            rows: vec![
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 1,
                    cells: styled_surface_row_cells(
                        "  /compact   Compact conversation history ",
                        normal,
                    ),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 2,
                    cells: styled_surface_row_cells(
                        "> /help      Show available commands      ",
                        normal,
                    ),
                },
            ],
            panes: vec![pane1_desc.clone()],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_select_help),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(None)
        ));
        let after_help = state.compose(110, 24).expect("after select /help patch");
        assert!(
            row_text(&after_help.frame, 23).contains("[/help] ｜ 查看帮助列表"),
            "bar after /help patch: {:?}",
            row_text(&after_help.frame, 23)
        );
        assert!(
            underlined_cols(&after_help.frame, 0).is_empty(),
            "menu change must clear old host underline"
        );

        // 5. Patch moving menu selection to Skill (/my-skill, row 3) while mouse stays stationary on "spaces"
        //    -> blocks fast-path, clears bar to idle (does NOT fall back to stationary mouse), no underline
        let patch_select_skill = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 2,
            surface_revision: 3,
            rows: vec![
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 2,
                    cells: styled_surface_row_cells(
                        "  /help      Show available commands      ",
                        normal,
                    ),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 3,
                    cells: styled_surface_row_cells(
                        "> /my-skill  Custom local workflow        ",
                        normal,
                    ),
                },
            ],
            panes: vec![pane1_desc.clone()],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_select_skill),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(None)
        ));
        let after_skill = state.compose(110, 24).expect("after select skill patch");
        assert!(
            row_text(&after_skill.frame, 23).contains("悬停译文：宿主+代理"),
            "bar after skill patch: {:?}",
            row_text(&after_skill.frame, 23)
        );
        assert!(underlined_cols(&after_skill.frame, 0).is_empty());

        // 6. Unrelated patch on focused pane (row 5 output) MUST keep fast-path (no redundant full compose)
        let patch_unrelated = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 3,
            surface_revision: 4,
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 0,
                y: 5,
                cells: styled_surface_row_cells(
                    "  streaming log line 42                   ",
                    normal,
                ),
            }],
            panes: vec![pane1_desc.clone()],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_unrelated),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(Some(_))
        ));

        // 7. Unfocused pane (pane_2) receiving a Prompt-Anchored slash menu patch MUST keep fast-path
        //    and MUST NOT hijack Hover Bar!
        let patch_unfocused = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 4,
            surface_revision: 5,
            rows: vec![
                crate::protocol::PaneSurfacePatchRow {
                    x: 45,
                    y: 0,
                    cells: styled_surface_row_cells("  > /                          ", normal),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 45,
                    y: 1,
                    cells: styled_surface_row_cells("> /help Show available commands", normal),
                },
            ],
            panes: vec![pane2_desc],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_unfocused),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(Some(_))
        ));

        // 8. Moving mouse again (1 col over on "spaces") restores mouse hover and underline
        let move_restore = state.handle_raw_events(vec![RawInputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: spaces_col + 2,
            row: 0,
            modifiers: KeyModifiers::empty(),
        })]);
        assert!(move_restore.repaint);
        let restored = state.compose(110, 24).expect("restored hover frame");
        assert!(row_text(&restored.frame, 23).contains("[spaces] ｜ 工作区列表栏"));
        assert_eq!(
            underlined_cols(&restored.frame, 0),
            (spaces_col..spaces_col + 6).collect::<Vec<_>>()
        );

        // 9. Even with Hover Underline active on row 0 ("spaces" in sidebar), an unfocused-pane
        //    patch on a non-overlapping horizontal range MUST still keep fast-path (no redundant repaint)
        let patch_unfocused_same_row = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 5,
            surface_revision: 6,
            rows: vec![crate::protocol::PaneSurfacePatchRow {
                x: 45,
                y: 0,
                cells: styled_surface_row_cells("  other unfocused output line  ", normal),
            }],
            panes: vec![state.pane_surface.as_ref().unwrap().panes[1].clone()],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_unfocused_same_row),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(Some(_))
        ));

        // 10. Closing the slash menu via surface patch on focused pane while mouse stays on "spaces"
        //     must block fast-path, clear the old underline, and return Hover Bar to idle!
        let patch_close_menu = crate::protocol::PaneSurfacePatch {
            boot_id: "boot-cn".into(),
            projection_revision: 1,
            base_surface_revision: 6,
            surface_revision: 7,
            rows: vec![
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 0,
                    cells: styled_surface_row_cells(
                        "  >                                       ",
                        normal,
                    ),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 1,
                    cells: styled_surface_row_cells(
                        "                                          ",
                        normal,
                    ),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 2,
                    cells: styled_surface_row_cells(
                        "                                          ",
                        normal,
                    ),
                },
                crate::protocol::PaneSurfacePatchRow {
                    x: 0,
                    y: 3,
                    cells: styled_surface_row_cells(
                        "                                          ",
                        normal,
                    ),
                },
            ],
            panes: vec![pane1_desc],
            cursor: None,
        };
        assert!(matches!(
            state.apply_pane_surface_patch(patch_close_menu),
            crate::client::shell::surface_patch::ClientPaneSurfacePatchOutcome::Applied(None)
        ));
        let after_close = state.compose(110, 24).expect("after close menu patch");
        assert!(
            row_text(&after_close.frame, 23).contains("悬停译文：宿主+代理"),
            "bar after closing menu: {:?}",
            row_text(&after_close.frame, 23)
        );
        assert!(underlined_cols(&after_close.frame, 0).is_empty());
    }
}
