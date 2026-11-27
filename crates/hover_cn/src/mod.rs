mod config;
mod dict;
mod menu;
mod sync;
mod width;

use std::path::{Path, PathBuf};

pub use config::{
    CN_REPO_RELEASES_URL, CONFIG_FILENAME, DEFAULT_SYNC_BASE_URL, DEFAULT_SYNC_KEY,
    DEFAULT_TOGGLE_KEY, HoverConfig, HoverMode, default_config_dir, default_config_path,
    default_dict_dir,
};
use dict::{AgentTarget, HoverEntry, LoadedDictionaries, load_dictionaries_from_dir};
pub use menu::MenuSelection;
pub use sync::{
    MANIFEST_FILENAME, RemoteFetcher, SyncCliOutput, SyncReport, SystemHttpFetcher,
    execute_sync_dicts_args, execute_sync_dicts_args_with, run_sync_cli, run_sync_cli_with,
    sync_dictionaries_to_dir,
};
pub use width::{char_display_cols, display_width};

/// Returns the user-facing interception message for `herdr update` in herdr-cn builds.
/// Returning `Option<String>` keeps upstream `self_update` free of dead-code warnings
/// while deterministically blocking official binary overwrites at runtime.
pub fn blocked_self_update_message() -> Option<String> {
    Some(format!(
        "self-update is disabled in herdr-cn to prevent overwriting with official English herdr.\n\
         请前往定制公开仓库获取更新：{CN_REPO_RELEASES_URL}\n\
         如需仅更新中文悬停词典，请运行：herdr sync-dicts"
    ))
}

pub const HOVER_BAR_SEPARATOR: &str = " ｜ ";
const ELLIPSIS: char = '…';
const EMPTY_DICT_GUIDANCE_FULL: &str =
    "未检测到本地词典 ｜ 请执行词典同步或解压 dicts.tar.gz 至 ~/.config/herdr/dicts/";
const EMPTY_DICT_GUIDANCE_SHORT: &str = "未检测到本地词典 ｜ 请同步外置词典";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub col: u16,
    pub row: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub const fn new(col: u16, row: u16, width: u16, height: u16) -> Self {
        Self {
            col,
            row,
            width,
            height,
        }
    }

    pub const fn contains(&self, col: u16, row: u16) -> bool {
        let end_col = self.col.saturating_add(self.width);
        let end_row = self.row.saturating_add(self.height);
        col >= self.col && col < end_col && row >= self.row && row < end_row
    }

    pub const fn intersects_row_span(&self, row: u16, start_col: u16, end_col: u16) -> bool {
        let rect_end_row = self.row.saturating_add(self.height);
        let rect_end_col = self.col.saturating_add(self.width);
        row >= self.row && row < rect_end_row && start_col < rect_end_col && end_col > self.col
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchZone {
    Host,
    Pane { agent: Option<AgentTarget> },
}

impl MatchZone {
    pub fn host() -> Self {
        Self::Host
    }

    pub fn agent(target: impl AsRef<str>) -> Self {
        Self::Pane {
            agent: AgentTarget::new(target),
        }
    }

    pub fn unbound_pane() -> Self {
        Self::Pane { agent: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CellColor {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CellStyle {
    pub fg: CellColor,
    pub bg: CellColor,
    pub modifiers: u16,
}

impl CellStyle {
    pub const BOLD: u16 = 1 << 0;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINED: u16 = 1 << 3;
    pub const REVERSED: u16 = 1 << 4;

    pub const fn new(fg: CellColor, bg: CellColor, modifiers: u16) -> Self {
        Self { fg, bg, modifiers }
    }

    pub const fn with_fg(mut self, fg: CellColor) -> Self {
        self.fg = fg;
        self
    }

    pub const fn with_bg(mut self, bg: CellColor) -> Self {
        self.bg = bg;
        self
    }

    pub const fn with_modifiers(mut self, modifiers: u16) -> Self {
        self.modifiers = modifiers;
        self
    }

    pub const fn has_modifier(self, flag: u16) -> bool {
        (self.modifiers & flag) != 0
    }

    pub const fn is_bold(self) -> bool {
        self.has_modifier(Self::BOLD)
    }

    pub const fn is_dim(self) -> bool {
        self.has_modifier(Self::DIM)
    }

    pub const fn is_reversed(self) -> bool {
        self.has_modifier(Self::REVERSED)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ZoneRegion {
    rect: Rect,
    zone: MatchZone,
    focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) ch: char,
    pub(crate) is_continuation: bool,
    pub(crate) style: CellStyle,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            is_continuation: false,
            style: CellStyle::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScreenFrame {
    cols: u16,
    rows: u16,
    grid: Vec<Vec<Cell>>,
    zones: Vec<ZoneRegion>,
}

struct RowSlice {
    chars: Vec<char>,
    char_start_col: Vec<u16>,
    char_end_col: Vec<u16>,
}

pub(crate) struct StyledRowSlice {
    pub(crate) chars: Vec<char>,
    pub(crate) char_start_col: Vec<u16>,
    pub(crate) styles: Vec<CellStyle>,
}

impl ScreenFrame {
    pub fn new(cols: u16, rows: u16) -> Self {
        let grid = vec![vec![Cell::default(); cols as usize]; rows as usize];
        Self {
            cols,
            rows,
            grid,
            zones: Vec::new(),
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn add_zone(&mut self, rect: Rect, zone: MatchZone) {
        self.zones.push(ZoneRegion {
            rect,
            zone,
            focused: false,
        });
    }

    pub fn add_focused_zone(&mut self, rect: Rect, zone: MatchZone) {
        self.zones.push(ZoneRegion {
            rect,
            zone,
            focused: true,
        });
    }

    pub fn set_cell(&mut self, row: u16, col: u16, ch: char, is_continuation: bool) {
        self.set_cell_styled(row, col, ch, is_continuation, CellStyle::default());
    }

    pub fn set_cell_styled(
        &mut self,
        row: u16,
        col: u16,
        ch: char,
        is_continuation: bool,
        style: CellStyle,
    ) {
        if row < self.rows && col < self.cols {
            self.grid[row as usize][col as usize] = Cell {
                ch,
                is_continuation,
                style,
            };
        }
    }

    pub fn put_str(&mut self, row: u16, col: u16, text: &str) -> u16 {
        self.put_str_styled(row, col, text, CellStyle::default())
    }

    pub fn put_str_styled(&mut self, row: u16, col: u16, text: &str, style: CellStyle) -> u16 {
        if row >= self.rows || col >= self.cols {
            return col;
        }
        let r = row as usize;
        let limit = self.cols as usize;
        let mut c = col as usize;

        for ch in text.chars() {
            let w = char_display_cols(ch);
            if c + w > limit {
                break;
            }
            if self.grid[r][c].is_continuation && c > 0 {
                self.grid[r][c - 1] = Cell::default();
            }
            if c + 1 < limit && self.grid[r][c + 1].is_continuation {
                self.grid[r][c + 1] = Cell::default();
            }

            self.grid[r][c] = Cell {
                ch,
                is_continuation: false,
                style,
            };
            if w == 2 {
                if c + 2 < limit && self.grid[r][c + 2].is_continuation {
                    self.grid[r][c + 2] = Cell::default();
                }
                self.grid[r][c + 1] = Cell {
                    ch: ' ',
                    is_continuation: true,
                    style,
                };
            }
            c += w;
        }

        c as u16
    }

    pub(crate) fn cell_at(&self, row: u16, col: u16) -> Cell {
        self.grid[row as usize][col as usize]
    }

    pub(crate) fn focused_zone(&self) -> Option<(usize, Rect, &MatchZone)> {
        self.zones
            .iter()
            .enumerate()
            .rev()
            .find(|(_, region)| region.focused)
            .map(|(idx, region)| (idx, region.rect, &region.zone))
    }

    pub fn focused_agent_rect(&self) -> Option<Rect> {
        self.focused_zone().and_then(|(_, rect, zone)| match zone {
            MatchZone::Pane { agent: Some(_) } => Some(rect),
            MatchZone::Host | MatchZone::Pane { agent: None } => None,
        })
    }

    pub(crate) fn topmost_zone_idx(&self, col: u16, row: u16) -> Option<usize> {
        self.zones
            .iter()
            .enumerate()
            .rev()
            .find_map(|(idx, region)| region.rect.contains(col, row).then_some(idx))
    }

    fn resolve_zone_and_col_bounds(&self, col: u16, row: u16) -> (&MatchZone, u16, u16) {
        let active_idx = self.topmost_zone_idx(col, row);
        let mut start = col;
        while start > 0 && self.topmost_zone_idx(start - 1, row) == active_idx {
            start -= 1;
        }
        let mut end = col + 1;
        while end < self.cols && self.topmost_zone_idx(end, row) == active_idx {
            end += 1;
        }
        let zone = match active_idx {
            Some(idx) => &self.zones[idx].zone,
            None => &MatchZone::Host,
        };
        (zone, start, end)
    }

    fn extract_row_slice(&self, row: u16, start_col: u16, end_col: u16) -> RowSlice {
        let r = row as usize;
        let s = start_col as usize;
        let e = end_col as usize;
        let width = e.saturating_sub(s);

        let mut chars = Vec::with_capacity(width);
        let mut char_start_col = Vec::with_capacity(width);
        let mut char_end_col = Vec::with_capacity(width);

        let mut c = s;
        while c < e {
            let cell = self.grid[r][c];
            if cell.is_continuation {
                c += 1;
                continue;
            }
            chars.push(cell.ch);
            let mut cell_end = c + 1;
            while cell_end < e && self.grid[r][cell_end].is_continuation {
                cell_end += 1;
            }
            char_start_col.push(c as u16);
            char_end_col.push(cell_end as u16);
            c = cell_end;
        }

        RowSlice {
            chars,
            char_start_col,
            char_end_col,
        }
    }

    pub(crate) fn extract_zone_row_slice(
        &self,
        row: u16,
        zone_idx: usize,
        start_col: u16,
        end_col: u16,
    ) -> StyledRowSlice {
        let mut chars = Vec::new();
        let mut char_start_col = Vec::new();
        let mut styles = Vec::new();

        let mut c = start_col;
        while c < end_col {
            if self.topmost_zone_idx(c, row) != Some(zone_idx) {
                c += 1;
                continue;
            }
            let cell = self.cell_at(row, c);
            if cell.is_continuation {
                c += 1;
                continue;
            }
            chars.push(cell.ch);
            char_start_col.push(c);
            styles.push(cell.style);
            c += 1;
            while c < end_col
                && self.topmost_zone_idx(c, row) == Some(zone_idx)
                && self.cell_at(row, c).is_continuation
            {
                c += 1;
            }
        }

        StyledRowSlice {
            chars,
            char_start_col,
            styles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitSpan {
    pub row: u16,
    pub start_col: u16,
    pub end_col: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameHoverOutput {
    pub bar_height: u16,
    pub bar_text: String,
    pub hit_span: Option<HitSpan>,
    pub underline_span: Option<HitSpan>,
    pub matched_key: Option<String>,
}

impl FrameHoverOutput {
    pub fn idle(bar_height: u16, bar_text: impl Into<String>) -> Self {
        Self {
            bar_height,
            bar_text: bar_text.into(),
            hit_span: None,
            underline_span: None,
            matched_key: None,
        }
    }
}

struct RowHit<'a> {
    entry: &'a HoverEntry,
    hit_span: HitSpan,
    underline_span: HitSpan,
}

#[derive(Debug, Clone)]
pub struct HoverEngine {
    config_path: Option<PathBuf>,
    dict_dir: PathBuf,
    config: HoverConfig,
    dicts: LoadedDictionaries,
}

impl HoverEngine {
    pub fn new(config_path: PathBuf, dict_dir: PathBuf) -> Self {
        let config = HoverConfig::load(&config_path);
        let dicts = load_dictionaries_from_dir(&dict_dir);
        Self {
            config_path: Some(config_path),
            dict_dir,
            config,
            dicts,
        }
    }

    pub fn load_default() -> Self {
        Self::new(default_config_path(), default_dict_dir())
    }

    pub fn load_from_dir(dict_dir: &Path) -> Self {
        Self {
            config_path: None,
            dict_dir: dict_dir.to_path_buf(),
            config: HoverConfig::default(),
            dicts: load_dictionaries_from_dir(dict_dir),
        }
    }

    pub fn config(&self) -> &HoverConfig {
        &self.config
    }

    pub fn mode(&self) -> HoverMode {
        self.config.mode()
    }

    pub fn bar_height(&self) -> u16 {
        self.mode().bar_height()
    }

    pub fn set_mode(&mut self, mode: HoverMode) -> Result<(), String> {
        let prev = self.config.mode();
        self.config.set_mode(mode);
        if let Some(path) = &self.config_path {
            if let Err(err) = self.config.save(path) {
                self.config.set_mode(prev);
                return Err(err);
            }
        }
        Ok(())
    }

    pub fn cycle_mode(&mut self) -> Result<HoverMode, String> {
        let next = self.mode().cycle();
        self.set_mode(next)?;
        Ok(next)
    }

    pub fn matches_toggle_key(&self, key: &str) -> bool {
        matches_configured_key(&self.config.toggle_key, key)
    }

    pub fn matches_sync_key(&self, key: &str) -> bool {
        matches_configured_key(&self.config.sync_key, key)
    }

    pub fn reload_dictionaries(&mut self) {
        self.dicts = load_dictionaries_from_dir(&self.dict_dir);
    }

    pub fn sync_dictionaries(&mut self) -> Result<SyncReport, String> {
        let fetcher = SystemHttpFetcher;
        self.sync_dictionaries_with(&fetcher)
    }

    pub fn sync_dictionaries_with<F: RemoteFetcher>(
        &mut self,
        fetcher: &F,
    ) -> Result<SyncReport, String> {
        if let Some(path) = &self.config_path {
            if path.exists() {
                let latest = HoverConfig::load(path);
                self.config.sync_base_url = latest.sync_base_url;
            }
        }
        let base_url = self.config.effective_sync_base_url().to_string();
        let report = sync_dictionaries_to_dir(&base_url, &self.dict_dir, fetcher)?;
        self.reload_dictionaries();
        Ok(report)
    }

    pub fn has_dictionaries(&self) -> bool {
        !self.dicts.is_empty()
    }

    pub fn evaluate_frame(
        &self,
        frame: &ScreenFrame,
        mouse_col: u16,
        mouse_row: u16,
        bar_cols: u16,
    ) -> FrameHoverOutput {
        let mode = self.mode();
        if !mode.is_active() {
            return FrameHoverOutput::idle(0, String::new());
        }

        let bar_height = mode.bar_height();
        if bar_cols == 0 {
            return FrameHoverOutput::idle(bar_height, String::new());
        }

        if !self.has_dictionaries() {
            return FrameHoverOutput::idle(bar_height, format_empty_dict_bar(bar_cols));
        }

        let idle_output = || {
            FrameHoverOutput::idle(
                bar_height,
                truncate_to_cols(mode.status_label(), bar_cols as usize),
            )
        };

        if mouse_col >= frame.cols() || mouse_row >= frame.rows() {
            return idle_output();
        }

        let (zone, zone_start_col, zone_end_col) =
            frame.resolve_zone_and_col_bounds(mouse_col, mouse_row);

        let candidates = match zone {
            MatchZone::Host if mode.host_enabled => self.dicts.host_entries(),
            MatchZone::Pane { agent: Some(agent) } if mode.agent_enabled => {
                self.dicts.agent_entries(agent)
            }
            MatchZone::Host | MatchZone::Pane { .. } => &[],
        };

        if candidates.is_empty() || zone_start_col >= zone_end_col {
            return idle_output();
        }

        let slice = frame.extract_row_slice(mouse_row, zone_start_col, zone_end_col);
        if let Some(hit) = match_row_slice(&slice, mouse_row, mouse_col, candidates) {
            return FrameHoverOutput {
                bar_height,
                bar_text: format_hover_bar(hit.entry, bar_cols),
                hit_span: Some(hit.hit_span),
                underline_span: Some(hit.underline_span),
                matched_key: Some(hit.entry.en.clone()),
            };
        }

        idle_output()
    }

    pub fn evaluate_focused_menu(&self, frame: &ScreenFrame, bar_cols: u16) -> MenuSelection {
        let mode = self.mode();
        if !mode.agent_enabled || bar_cols == 0 || !self.has_dictionaries() {
            return MenuSelection::None;
        }
        menu::detect_focused_menu_selection(frame, &self.dicts, mode.bar_height(), bar_cols)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum InteractionPriority {
    #[default]
    Menu,
    Mouse,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum MenuSelectionKey {
    #[default]
    None,
    Matched {
        row: u16,
        command: String,
    },
    Unmapped {
        row: u16,
        command: String,
    },
}

impl MenuSelectionKey {
    fn from_selection(selection: &MenuSelection) -> Self {
        match selection {
            MenuSelection::None => Self::None,
            MenuSelection::Matched { row, command, .. } => Self::Matched {
                row: *row,
                command: command.clone(),
            },
            MenuSelection::Unmapped { row, command } => Self::Unmapped {
                row: *row,
                command: command.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HoverPriorityState {
    priority: InteractionPriority,
    last_mouse_pos: Option<(u16, u16)>,
    last_menu: MenuSelectionKey,
}

impl HoverPriorityState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.priority = InteractionPriority::Menu;
        self.last_mouse_pos = None;
        self.last_menu = MenuSelectionKey::None;
    }

    pub fn preview(
        &self,
        engine: &HoverEngine,
        frame: &ScreenFrame,
        mouse_pos: Option<(u16, u16)>,
        bar_cols: u16,
    ) -> FrameHoverOutput {
        let mut cloned = self.clone();
        cloned.evaluate(engine, frame, mouse_pos, bar_cols)
    }

    pub fn evaluate(
        &mut self,
        engine: &HoverEngine,
        frame: &ScreenFrame,
        mouse_pos: Option<(u16, u16)>,
        bar_cols: u16,
    ) -> FrameHoverOutput {
        let mouse_out = match mouse_pos {
            Some((col, row)) => engine.evaluate_frame(frame, col, row, bar_cols),
            None => engine.evaluate_frame(frame, u16::MAX, u16::MAX, bar_cols),
        };
        let mode = engine.mode();
        if !mode.is_active() || bar_cols == 0 || !engine.has_dictionaries() {
            self.last_mouse_pos = mouse_pos;
            self.last_menu = MenuSelectionKey::None;
            return mouse_out;
        }

        let idle_out = FrameHoverOutput::idle(
            mode.bar_height(),
            truncate_to_cols(mode.status_label(), bar_cols as usize),
        );

        let mouse_changed = mouse_pos != self.last_mouse_pos;
        self.last_mouse_pos = mouse_pos;

        if !mode.agent_enabled {
            self.last_menu = MenuSelectionKey::None;
            if mouse_changed {
                self.priority = InteractionPriority::Mouse;
            }
            return mouse_out;
        }

        let menu = engine.evaluate_focused_menu(frame, bar_cols);
        let menu_key = MenuSelectionKey::from_selection(&menu);
        let menu_changed = menu_key != self.last_menu;
        self.last_menu = menu_key;

        if menu_changed {
            self.priority = InteractionPriority::Menu;
        } else if mouse_changed {
            self.priority = InteractionPriority::Mouse;
        }

        match self.priority {
            InteractionPriority::Mouse => {
                if mouse_out.matched_key.is_some() {
                    mouse_out
                } else if let MenuSelection::Matched { output, .. } = menu {
                    output
                } else {
                    idle_out
                }
            }
            InteractionPriority::Menu => match menu {
                MenuSelection::Matched { output, .. } => output,
                MenuSelection::Unmapped { .. } | MenuSelection::None => idle_out,
            },
        }
    }
}

fn is_box_char(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{259F}')
}

pub(crate) fn is_vertical_border_char(ch: char) -> bool {
    matches!(
        ch,
        '│' | '┃' | '║' | '╎' | '╏' | '┆' | '┇' | '┊' | '┋'
            | '├' | '┤' | '╞' | '╡' | '╟' | '╢' | '╠' | '╣' | '┼'
            | '\u{2580}'..='\u{259F}'
    )
}

fn is_ascii_word_neighbor(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '/')
}

pub(crate) fn has_valid_boundaries(chars: &[char], pos: usize, end: usize, needle: &[char]) -> bool {
    let first = needle[0];
    if first == '/' {
        let left_ok = pos == 0 || chars[pos - 1].is_whitespace() || is_box_char(chars[pos - 1]);
        let right_ok =
            end == chars.len() || chars[end].is_whitespace() || is_box_char(chars[end]);
        return left_ok && right_ok;
    }

    let left_ok = if first.is_ascii_alphanumeric() {
        pos == 0 || !is_ascii_word_neighbor(chars[pos - 1])
    } else {
        true
    };
    let last = *needle.last().unwrap_or(&first);
    let right_ok = if last.is_ascii_alphanumeric() {
        end == chars.len() || !is_ascii_word_neighbor(chars[end])
    } else {
        true
    };
    left_ok && right_ok
}

pub(crate) fn is_valid_menu_prefix(prefix: &[char]) -> bool {
    let mut glyph_count = 0usize;
    for &ch in prefix {
        if ch.is_whitespace() {
            continue;
        }
        if ch.is_alphanumeric() || ch == '/' {
            return false;
        }
        glyph_count += 1;
        if glyph_count > 2 {
            return false;
        }
    }
    true
}

fn is_menu_gap_char(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '-' | '─' | '—' | ':' | '·')
}

pub(crate) fn find_menu_description_end(after_cmd: &[char], desc_prefix: &[char]) -> Option<usize> {
    if desc_prefix.is_empty() || after_cmd.len() <= desc_prefix.len() {
        return None;
    }
    let mut gap_len = 0usize;
    let mut saw_ws = false;
    while gap_len + desc_prefix.len() <= after_cmd.len() {
        if saw_ws && &after_cmd[gap_len..gap_len + desc_prefix.len()] == desc_prefix {
            return Some(gap_len + desc_prefix.len());
        }
        let ch = after_cmd[gap_len];
        if ch.is_whitespace() {
            saw_ws = true;
        } else if !is_menu_gap_char(ch) {
            return None;
        }
        gap_len += 1;
    }
    None
}

fn try_menu_hotzone_cols(
    slice: &RowSlice,
    pos: usize,
    end: usize,
    entry: &HoverEntry,
) -> Option<(u16, u16)> {
    if entry.en_chars.first() != Some(&'/') || entry.en_desc_prefix_chars.is_empty() {
        return None;
    }

    let left_box_idx = (0..pos).rev().find(|&i| is_vertical_border_char(slice.chars[i]));
    let prefix_start = left_box_idx.map(|i| i + 1).unwrap_or(0);
    if !is_valid_menu_prefix(&slice.chars[prefix_start..pos]) {
        return None;
    }

    let desc_rel_end = find_menu_description_end(&slice.chars[end..], &entry.en_desc_prefix_chars)?;
    let desc_end = end + desc_rel_end;
    let right_box_idx =
        (desc_end..slice.chars.len()).find(|&i| is_vertical_border_char(slice.chars[i]));
    let search_end = right_box_idx.unwrap_or(slice.chars.len());

    let start_col = match left_box_idx {
        Some(lb) => slice.char_end_col[lb],
        None => {
            let first_non_ws = (0..=pos)
                .find(|&i| !slice.chars[i].is_whitespace())
                .unwrap_or(pos);
            slice.char_start_col[first_non_ws]
        }
    };
    let end_col = match (left_box_idx, right_box_idx) {
        (Some(_), Some(rb)) => slice.char_start_col[rb],
        _ => {
            let last_non_ws = (pos..search_end)
                .rev()
                .find(|&i| !slice.chars[i].is_whitespace())
                .unwrap_or(end - 1);
            slice.char_end_col[last_non_ws]
        }
    };

    (start_col < end_col).then_some((start_col, end_col))
}

fn find_candidate_hit<'a>(
    slice: &RowSlice,
    row: u16,
    mouse_col: u16,
    candidates: &'a [HoverEntry],
    menu_only: bool,
) -> Option<RowHit<'a>> {
    for entry in candidates {
        let needle = &entry.en_chars;
        if needle.is_empty() || needle.len() > slice.chars.len() {
            continue;
        }
        if menu_only && (needle.first() != Some(&'/') || entry.en_desc_prefix_chars.is_empty()) {
            continue;
        }

        for pos in 0..=(slice.chars.len() - needle.len()) {
            let end = pos + needle.len();
            if &slice.chars[pos..end] != needle.as_slice()
                || !has_valid_boundaries(&slice.chars, pos, end, needle)
            {
                continue;
            }
            let underline_span = HitSpan {
                row,
                start_col: slice.char_start_col[pos],
                end_col: slice.char_end_col[end - 1],
            };
            let span_cols = if menu_only {
                try_menu_hotzone_cols(slice, pos, end, entry)
            } else {
                Some((underline_span.start_col, underline_span.end_col))
            };
            if let Some((start_col, end_col)) = span_cols {
                if start_col <= mouse_col && mouse_col < end_col {
                    return Some(RowHit {
                        entry,
                        hit_span: HitSpan {
                            row,
                            start_col,
                            end_col,
                        },
                        underline_span,
                    });
                }
            }
        }
    }
    None
}

fn match_row_slice<'a>(
    slice: &RowSlice,
    row: u16,
    mouse_col: u16,
    candidates: &'a [HoverEntry],
) -> Option<RowHit<'a>> {
    if slice.chars.is_empty() {
        return None;
    }
    find_candidate_hit(slice, row, mouse_col, candidates, true)
        .or_else(|| find_candidate_hit(slice, row, mouse_col, candidates, false))
}

fn format_empty_dict_bar(bar_cols: u16) -> String {
    let max_cols = bar_cols as usize;
    if display_width(EMPTY_DICT_GUIDANCE_FULL) <= max_cols {
        return EMPTY_DICT_GUIDANCE_FULL.to_string();
    }
    truncate_to_cols(EMPTY_DICT_GUIDANCE_SHORT, max_cols)
}

fn matches_configured_key(configured: &str, token: &str) -> bool {
    let trimmed = configured.trim();
    if trimmed == token {
        return true;
    }
    if let Some(rest) = trimmed
        .strip_prefix("shift+")
        .or_else(|| trimmed.strip_prefix("SHIFT+"))
    {
        let mut chars = rest.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            return ch.to_ascii_uppercase().to_string() == token;
        }
    }
    false
}

pub(crate) fn format_hover_bar(entry: &HoverEntry, bar_cols: u16) -> String {
    let max_cols = bar_cols as usize;
    let head = format!("[{}]{}{}", entry.en, HOVER_BAR_SEPARATOR, entry.zh);

    if !entry.usage.is_empty() {
        let with_usage = if entry.detail.is_empty() {
            format!("{head}{HOVER_BAR_SEPARATOR}{}", entry.usage)
        } else {
            format!(
                "{head}{HOVER_BAR_SEPARATOR}{}{HOVER_BAR_SEPARATOR}{}",
                entry.detail, entry.usage
            )
        };
        if display_width(&with_usage) <= max_cols {
            return with_usage;
        }
    }

    if !entry.detail.is_empty() {
        let with_detail = format!("{head}{HOVER_BAR_SEPARATOR}{}", entry.detail);
        if display_width(&with_detail) <= max_cols {
            return with_detail;
        }
    }

    truncate_to_cols(&head, max_cols)
}

pub fn truncate_to_cols(text: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return String::new();
    }
    if display_width(text) <= max_cols {
        return text.to_string();
    }

    let ellipsis_cols = char_display_cols(ELLIPSIS);
    let budget = max_cols.saturating_sub(ellipsis_cols);
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = char_display_cols(ch);
        if used + w > budget {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push(ELLIPSIS);
    out
}
