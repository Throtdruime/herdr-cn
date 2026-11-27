use super::dict::{HoverEntry, LoadedDictionaries};
use super::{
    CellColor, CellStyle, FrameHoverOutput, MatchZone, ScreenFrame, StyledRowSlice,
    find_menu_description_end, format_hover_bar, has_valid_boundaries, is_valid_menu_prefix,
    is_vertical_border_char,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuSelection {
    None,
    Matched {
        row: u16,
        command: String,
        output: FrameHoverOutput,
    },
    Unmapped {
        row: u16,
        command: String,
    },
}

enum CandidateKind<'a> {
    BuiltIn(&'a HoverEntry),
    Unmapped(String),
}

struct MenuCandidate<'a> {
    row: u16,
    left_box_col: Option<u16>,
    cmd_start_col: u16,
    has_indicator: bool,
    cmd_style: CellStyle,
    base_bg: CellColor,
    kind: CandidateKind<'a>,
}

fn is_selection_indicator(ch: char) -> bool {
    matches!(ch, '❯' | '>' | '›' | '▸' | '▶')
}

fn is_unmapped_cmd_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':')
}

fn build_candidate<'a>(
    slice: &StyledRowSlice,
    row: u16,
    pos: usize,
    kind: CandidateKind<'a>,
) -> Option<MenuCandidate<'a>> {
    let left_box_idx = (0..pos)
        .rev()
        .find(|&i| is_vertical_border_char(slice.chars[i]));
    let prefix_start = left_box_idx.map(|i| i + 1).unwrap_or(0);
    if !is_valid_menu_prefix(&slice.chars[prefix_start..pos]) {
        return None;
    }

    let has_indicator = slice.chars[prefix_start..pos]
        .iter()
        .copied()
        .any(is_selection_indicator);
    let left_box_col = left_box_idx.map(|i| slice.char_start_col[i]);
    let base_bg = left_box_idx
        .map(|i| slice.styles[i].bg)
        .unwrap_or(CellColor::Default);

    Some(MenuCandidate {
        row,
        left_box_col,
        cmd_start_col: slice.char_start_col[pos],
        has_indicator,
        cmd_style: slice.styles[pos],
        base_bg,
        kind,
    })
}

fn parse_builtin_candidate<'a>(
    slice: &StyledRowSlice,
    row: u16,
    candidates: &'a [HoverEntry],
) -> Option<MenuCandidate<'a>> {
    for entry in candidates {
        let needle = &entry.en_chars;
        if needle.first() != Some(&'/')
            || entry.en_desc_prefix_chars.is_empty()
            || needle.len() > slice.chars.len()
        {
            continue;
        }

        for pos in 0..=(slice.chars.len() - needle.len()) {
            let end = pos + needle.len();
            if &slice.chars[pos..end] != needle.as_slice()
                || !has_valid_boundaries(&slice.chars, pos, end, needle)
            {
                continue;
            }
            if find_menu_description_end(&slice.chars[end..], &entry.en_desc_prefix_chars).is_none()
            {
                continue;
            }
            if let Some(candidate) = build_candidate(slice, row, pos, CandidateKind::BuiltIn(entry))
            {
                return Some(candidate);
            }
        }
    }
    None
}

fn parse_unmapped_candidate<'a>(
    slice: &StyledRowSlice,
    row: u16,
) -> Option<MenuCandidate<'a>> {
    for pos in 0..slice.chars.len() {
        if slice.chars[pos] != '/' {
            continue;
        }
        let Some(&first_after) = slice.chars.get(pos + 1) else {
            continue;
        };
        if !first_after.is_ascii_alphanumeric() {
            continue;
        }

        let mut end = pos + 2;
        while end < slice.chars.len() && is_unmapped_cmd_char(slice.chars[end]) {
            end += 1;
        }
        if !has_valid_boundaries(&slice.chars, pos, end, &slice.chars[pos..end]) {
            continue;
        }

        // Require whitespace followed by non-empty description text (excludes bare prompts like `> /com`).
        let mut desc_idx = end;
        let mut saw_ws = false;
        let mut hit_border = false;
        while desc_idx < slice.chars.len() {
            let ch = slice.chars[desc_idx];
            if ch.is_whitespace() {
                saw_ws = true;
                desc_idx += 1;
            } else if is_vertical_border_char(ch) {
                hit_border = true;
                break;
            } else {
                break;
            }
        }
        if !saw_ws || hit_border || desc_idx >= slice.chars.len() {
            continue;
        }

        let command: String = slice.chars[pos..end].iter().collect();
        if let Some(candidate) = build_candidate(slice, row, pos, CandidateKind::Unmapped(command))
        {
            return Some(candidate);
        }
    }
    None
}

fn find_unique_match<F>(block: &[MenuCandidate<'_>], pred: F) -> Option<usize>
where
    F: Fn(&MenuCandidate<'_>) -> bool,
{
    let mut found = None;
    for (idx, item) in block.iter().enumerate() {
        if pred(item) {
            if found.is_some() {
                return None;
            }
            found = Some(idx);
        }
    }
    found
}

fn find_unique_outlier<T: Copy + Eq>(values: &[T]) -> Option<usize> {
    if values.len() < 3 {
        return None;
    }
    let majority = if values[0] == values[1] || values[0] == values[2] {
        values[0]
    } else if values[1] == values[2] {
        values[1]
    } else {
        return None;
    };

    let mut outlier = None;
    for (idx, &val) in values.iter().enumerate() {
        if val != majority {
            if outlier.is_some() {
                return None;
            }
            outlier = Some(idx);
        }
    }
    outlier
}

fn resolve_block_base_bg(
    frame: &ScreenFrame,
    focused_idx: usize,
    start_row: u16,
    end_row: u16,
    block: &[MenuCandidate<'_>],
) -> CellColor {
    if let Some(first) = block.first() {
        if first.left_box_col.is_some() {
            return first.base_bg;
        }
        let sample_col = first.cmd_start_col;
        if first.row > start_row {
            let above = first.row - 1;
            if frame.topmost_zone_idx(sample_col, above) == Some(focused_idx) {
                return frame.cell_at(above, sample_col).style.bg;
            }
        }
        if let Some(last) = block.last() {
            if last.row + 1 < end_row {
                let below = last.row + 1;
                if frame.topmost_zone_idx(sample_col, below) == Some(focused_idx) {
                    return frame.cell_at(below, sample_col).style.bg;
                }
            }
        }
    }
    CellColor::Default
}

fn select_index_in_block(block: &[MenuCandidate<'_>], base_bg: CellColor) -> Option<usize> {
    if block.is_empty() {
        return None;
    }

    // 1. Unique left selection indicator (e.g. `❯`, `>`, `›`, `▸`, `▶`)
    if let Some(idx) = find_unique_match(block, |c| c.has_indicator) {
        return Some(idx);
    }

    // 2. Single-row filtered menu: requires an explicit highlight style
    if block.len() == 1 {
        let style = block[0].cmd_style;
        let is_highlighted = style.is_reversed()
            || style.bg != base_bg
            || (style.fg != CellColor::Default && !style.is_dim())
            || style.is_bold();
        return is_highlighted.then_some(0);
    }

    // 3. Multi-row relative style comparison (strongest visual signals first)
    if let Some(idx) = find_unique_match(block, |c| c.cmd_style.is_reversed()) {
        return Some(idx);
    }

    // Prefer a unique non-default bg first so a shaded input box above a borderless menu cannot invert selection.
    if let Some(idx) = find_unique_match(block, |c| c.cmd_style.bg != CellColor::Default) {
        return Some(idx);
    }
    if let Some(idx) = find_unique_match(block, |c| c.cmd_style.bg != base_bg) {
        return Some(idx);
    }
    let bgs: Vec<CellColor> = block.iter().map(|c| c.cmd_style.bg).collect();
    if let Some(idx) = find_unique_outlier(&bgs) {
        return Some(idx);
    }

    if let Some(idx) = find_unique_match(block, |c| {
        c.cmd_style.fg != CellColor::Default && !c.cmd_style.is_dim()
    }) {
        return Some(idx);
    }
    let fgs: Vec<CellColor> = block.iter().map(|c| c.cmd_style.fg).collect();
    if let Some(idx) = find_unique_outlier(&fgs) {
        return Some(idx);
    }

    if let Some(idx) = find_unique_match(block, |c| c.cmd_style.is_bold()) {
        return Some(idx);
    }
    if let Some(idx) = find_unique_match(block, |c| !c.cmd_style.is_dim()) {
        return Some(idx);
    }

    None
}

pub(crate) fn detect_focused_menu_selection(
    frame: &ScreenFrame,
    dicts: &LoadedDictionaries,
    bar_height: u16,
    bar_cols: u16,
) -> MenuSelection {
    let Some((focused_idx, rect, zone)) = frame.focused_zone() else {
        return MenuSelection::None;
    };
    let MatchZone::Pane { agent: Some(agent) } = zone else {
        return MenuSelection::None;
    };
    let entries = dicts.agent_entries(agent);
    if entries.is_empty() {
        return MenuSelection::None;
    }

    let start_row = rect.row.min(frame.rows());
    let end_row = rect.row.saturating_add(rect.height).min(frame.rows());
    let start_col = rect.col.min(frame.cols());
    let end_col = rect.col.saturating_add(rect.width).min(frame.cols());
    if start_row >= end_row || start_col >= end_col {
        return MenuSelection::None;
    }

    let mut blocks: Vec<Vec<MenuCandidate<'_>>> = Vec::new();
    let mut current: Vec<MenuCandidate<'_>> = Vec::new();

    for row in start_row..end_row {
        let slice = frame.extract_zone_row_slice(row, focused_idx, start_col, end_col);
        let parsed = parse_builtin_candidate(&slice, row, entries)
            .or_else(|| parse_unmapped_candidate(&slice, row));

        match parsed {
            Some(candidate) => {
                let belongs = current.last().is_some_and(|prev| {
                    prev.row + 1 == candidate.row
                        && prev.left_box_col == candidate.left_box_col
                        && prev.cmd_start_col.abs_diff(candidate.cmd_start_col) <= 2
                });
                if !belongs && !current.is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
                current.push(candidate);
            }
            None => {
                if !current.is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    for block in blocks.into_iter().rev() {
        let has_builtin = block
            .iter()
            .any(|item| matches!(item.kind, CandidateKind::BuiltIn(_)));
        if !has_builtin {
            continue;
        }
        let base_bg = resolve_block_base_bg(frame, focused_idx, start_row, end_row, &block);
        if let Some(sel_idx) = select_index_in_block(&block, base_bg) {
            let selected = &block[sel_idx];
            return match &selected.kind {
                CandidateKind::BuiltIn(entry) => MenuSelection::Matched {
                    row: selected.row,
                    command: entry.en.clone(),
                    output: FrameHoverOutput {
                        bar_height,
                        bar_text: format_hover_bar(entry, bar_cols),
                        hit_span: None,
                        underline_span: None,
                        matched_key: Some(entry.en.clone()),
                    },
                },
                CandidateKind::Unmapped(command) => MenuSelection::Unmapped {
                    row: selected.row,
                    command: command.clone(),
                },
            };
        }
    }

    MenuSelection::None
}
