use super::dict::{AgentTarget, HoverEntry, LoadedDictionaries};
use super::{
    FrameHoverOutput, HitSpan, MatchZone, Rect, RowHit, RowSlice, ScreenFrame,
    find_menu_description_start, format_hover_bar, has_valid_boundaries, is_vertical_border_char,
};

const MAX_GAP_LINES: usize = 3;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuDirection {
    Below,
    Above,
}

#[derive(Debug, Clone, Copy)]
struct AgentSlashProfile {
    indicators: &'static [char],
    direction: MenuDirection,
    allow_fallback_direction: bool,
}

fn agent_slash_profile(agent: &AgentTarget) -> AgentSlashProfile {
    match agent.as_str() {
        "agy" => AgentSlashProfile {
            indicators: &['>'],
            direction: MenuDirection::Below,
            allow_fallback_direction: false,
        },
        "claude" => AgentSlashProfile {
            indicators: &['❯'],
            direction: MenuDirection::Below,
            allow_fallback_direction: false,
        },
        "codex" => AgentSlashProfile {
            indicators: &['›'],
            direction: MenuDirection::Above,
            allow_fallback_direction: false,
        },
        _ => AgentSlashProfile {
            indicators: &['>', '❯', '›'],
            direction: MenuDirection::Below,
            allow_fallback_direction: true,
        },
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PromptAnchor {
    pub(crate) row: u16,
    pub(crate) cmd_span: Option<(u16, u16)>,
    pub(crate) command: Option<String>,
}

pub(crate) struct MenuRow<'a> {
    pub(crate) row: u16,
    left_box_col: Option<u16>,
    pub(crate) cmd_start_col: u16,
    pub(crate) cmd_end_col: u16,
    pub(crate) hit_start_col: u16,
    pub(crate) hit_end_col: u16,
    pub(crate) command: String,
    pub(crate) has_indicator: bool,
    has_description: bool,
    pub(crate) entry: Option<&'a HoverEntry>,
}

pub(crate) struct SlashRegion<'a> {
    pub(crate) prompt_row: Option<PromptAnchor>,
    pub(crate) menu_rows: Vec<MenuRow<'a>>,
    pub(crate) selected_index: Option<usize>,
}

impl<'a> SlashRegion<'a> {
    fn empty() -> Self {
        Self {
            prompt_row: None,
            menu_rows: Vec::new(),
            selected_index: None,
        }
    }

    fn prompt_only(anchor: PromptAnchor) -> Self {
        Self {
            prompt_row: Some(anchor),
            menu_rows: Vec::new(),
            selected_index: None,
        }
    }
}

enum PromptLine {
    Slash {
        anchor: PromptAnchor,
        has_args: bool,
    },
    NonSlash,
}

fn is_cmd_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':')
}

fn is_horizontal_divider_char(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{257F}' | '-' | '=' | '_')
}

fn is_scroll_hint_line(trimmed: &[char]) -> bool {
    let text: String = trimmed.iter().collect();
    let lower = text.to_ascii_lowercase();
    if !lower.contains("more") {
        return false;
    }
    let first = trimmed[0];
    let starts_with_marker =
        matches!(first, '↑' | '↓' | '▲' | '▼' | '⌃' | '⌄' | '…' | '.' | '(')
            || first.is_ascii_digit();
    let has_digit = trimmed.iter().any(|ch| ch.is_ascii_digit());
    starts_with_marker && has_digit
}

fn is_gap_line(slice: &RowSlice) -> bool {
    let trimmed: Vec<char> = slice
        .chars
        .iter()
        .copied()
        .filter(|&ch| !ch.is_whitespace() && !is_vertical_border_char(ch))
        .collect();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.iter().all(|&ch| is_horizontal_divider_char(ch)) {
        return true;
    }
    is_scroll_hint_line(&trimmed)
}

fn is_valid_menu_prefix_for_profile(prefix: &[char], indicators: &[char]) -> (bool, bool) {
    let mut indicator_count = 0usize;
    for &ch in prefix {
        if ch.is_whitespace() {
            continue;
        }
        if indicators.contains(&ch) {
            indicator_count += 1;
            if indicator_count > 1 {
                return (false, false);
            }
        } else {
            return (false, false);
        }
    }
    (true, indicator_count == 1)
}

fn parse_prompt_line(slice: &RowSlice, row: u16, indicators: &[char]) -> Option<PromptLine> {
    let chars = &slice.chars;
    let mut idx = chars.iter().position(|ch| !ch.is_whitespace())?;

    if is_vertical_border_char(chars[idx]) {
        idx += 1;
        while idx < chars.len() && chars[idx].is_whitespace() {
            idx += 1;
        }
        if idx >= chars.len() {
            return None;
        }
    }

    if !indicators.contains(&chars[idx]) {
        return None;
    }
    idx += 1;

    // Require end-of-line, right border, or whitespace immediately after the prompt indicator
    if idx < chars.len() && !chars[idx].is_whitespace() && !is_vertical_border_char(chars[idx]) {
        return None;
    }

    while idx < chars.len() && chars[idx].is_whitespace() {
        idx += 1;
    }

    if idx >= chars.len() || is_vertical_border_char(chars[idx]) {
        return Some(PromptLine::NonSlash);
    }

    if chars[idx] != '/' {
        return Some(PromptLine::NonSlash);
    }

    let slash_pos = idx;
    let mut end = slash_pos + 1;
    let mut command = None;
    let mut cmd_span = None;

    if let Some(&first_after) = chars.get(end) {
        if first_after.is_ascii_alphanumeric() {
            end += 1;
            while end < chars.len() && is_cmd_char(chars[end]) {
                end += 1;
            }
            if !has_valid_boundaries(chars, slash_pos, end, &chars[slash_pos..end]) {
                return Some(PromptLine::NonSlash);
            }
            command = Some(chars[slash_pos..end].iter().collect());
            cmd_span = Some((slice.char_start_col[slash_pos], slice.char_end_col[end - 1]));
        } else if !first_after.is_whitespace() && !is_vertical_border_char(first_after) {
            return Some(PromptLine::NonSlash);
        }
    }

    let mut rest = end;
    while rest < chars.len() && chars[rest].is_whitespace() {
        rest += 1;
    }
    let has_args = rest < chars.len() && !is_vertical_border_char(chars[rest]);

    Some(PromptLine::Slash {
        anchor: PromptAnchor {
            row,
            cmd_span,
            command,
        },
        has_args,
    })
}

fn parse_menu_candidate<'a>(
    slice: &RowSlice,
    row: u16,
    indicators: &[char],
    entries: &'a [HoverEntry],
) -> Option<MenuRow<'a>> {
    let chars = &slice.chars;
    for pos in 0..chars.len() {
        if chars[pos] != '/' {
            continue;
        }
        let Some(&first_after) = chars.get(pos + 1) else {
            continue;
        };
        if !first_after.is_ascii_alphanumeric() {
            continue;
        }

        let mut end = pos + 2;
        while end < chars.len() && is_cmd_char(chars[end]) {
            end += 1;
        }
        if !has_valid_boundaries(chars, pos, end, &chars[pos..end]) {
            continue;
        }

        let left_box_idx = (0..pos).rev().find(|&i| is_vertical_border_char(chars[i]));
        let prefix_start = left_box_idx.map(|i| i + 1).unwrap_or(0);
        let (prefix_ok, has_indicator) =
            is_valid_menu_prefix_for_profile(&chars[prefix_start..pos], indicators);
        if !prefix_ok {
            continue;
        }

        let right_box_idx = (end..chars.len()).find(|&i| is_vertical_border_char(chars[i]));
        let search_end = right_box_idx.unwrap_or(chars.len());
        let has_description = find_menu_description_start(&chars[end..search_end]).is_some();

        let hit_start_col = match left_box_idx {
            Some(lb) => slice.char_end_col[lb],
            None => {
                let first_non_ws = (0..=pos)
                    .find(|&i| !chars[i].is_whitespace())
                    .unwrap_or(pos);
                slice.char_start_col[first_non_ws]
            }
        };
        let hit_end_col = match (left_box_idx, right_box_idx) {
            (Some(_), Some(rb)) => slice.char_start_col[rb],
            _ => {
                let last_non_ws = (pos..search_end)
                    .rev()
                    .find(|&i| !chars[i].is_whitespace())
                    .unwrap_or(end - 1);
                slice.char_end_col[last_non_ws]
            }
        };

        let command: String = chars[pos..end].iter().collect();
        let entry = entries.iter().find(|entry| entry.en == command);

        return Some(MenuRow {
            row,
            left_box_col: left_box_idx.map(|i| slice.char_start_col[i]),
            cmd_start_col: slice.char_start_col[pos],
            cmd_end_col: slice.char_end_col[end - 1],
            hit_start_col,
            hit_end_col,
            command,
            has_indicator,
            has_description,
            entry,
        });
    }
    None
}

fn is_aligned_neighbor(prev: &MenuRow<'_>, next: &MenuRow<'_>) -> bool {
    prev.left_box_col == next.left_box_col && prev.cmd_start_col.abs_diff(next.cmd_start_col) <= 2
}

fn find_unique_indicator(rows: &[MenuRow<'_>]) -> Option<usize> {
    let mut found = None;
    for (idx, row) in rows.iter().enumerate() {
        if row.has_indicator {
            if found.is_some() {
                return None;
            }
            found = Some(idx);
        }
    }
    found
}

fn is_valid_menu_block(block: &[MenuRow<'_>]) -> bool {
    match block.len() {
        0 => false,
        1 => block[0].has_description,
        _ => true,
    }
}

fn align_menu_block_hit_start(block: &mut [MenuRow<'_>]) {
    if let Some(min_start) = block.iter().map(|r| r.hit_start_col).min() {
        for row in block {
            row.hit_start_col = row.hit_start_col.min(min_start);
        }
    }
}

fn scan_below<'a>(
    rows: &[(u16, RowSlice)],
    indicators: &[char],
    entries: &'a [HoverEntry],
) -> SlashRegion<'a> {
    if rows.is_empty() {
        return SlashRegion::empty();
    }

    let mut i = rows.len() - 1;
    loop {
        let (row_num, ref slice) = rows[i];

        if let Some(first_cand) = parse_menu_candidate(slice, row_num, indicators, entries) {
            let mut has_ind = first_cand.has_indicator;
            let mut block = vec![first_cand];
            let mut top = i;

            while top > 0 {
                let prev_idx = top - 1;
                let (prev_row, ref prev_slice) = rows[prev_idx];

                // If the menu block already has an indicator and the row immediately above is an
                // active slash prompt (no args/description), stop so it pairs as the Prompt Anchor.
                let prev_is_prompt = matches!(
                    parse_prompt_line(prev_slice, prev_row, indicators),
                    Some(PromptLine::Slash {
                        has_args: false,
                        ..
                    })
                );
                if prev_is_prompt {
                    let misaligned = parse_menu_candidate(prev_slice, prev_row, indicators, entries)
                        .is_some_and(|c| c.cmd_start_col != block.last().unwrap().cmd_start_col);
                    if has_ind || misaligned {
                        break;
                    }
                }

                let Some(next_cand) = parse_menu_candidate(prev_slice, prev_row, indicators, entries)
                else {
                    break;
                };
                if !is_aligned_neighbor(block.last().unwrap(), &next_cand) {
                    break;
                }
                has_ind |= next_cand.has_indicator;
                block.push(next_cand);
                top = prev_idx;
            }

            block.reverse();

            if is_valid_menu_block(&block) && top > 0 {
                let mut check = top - 1;
                let mut gap_count = 0usize;
                loop {
                    let (check_row, ref check_slice) = rows[check];
                    if let Some(PromptLine::Slash {
                        anchor,
                        has_args: false,
                    }) = parse_prompt_line(check_slice, check_row, indicators)
                    {
                        align_menu_block_hit_start(&mut block);
                        let selected_index = find_unique_indicator(&block);
                        return SlashRegion {
                            prompt_row: Some(anchor),
                            menu_rows: block,
                            selected_index,
                        };
                    }
                    if gap_count < MAX_GAP_LINES && is_gap_line(check_slice) && check > 0 {
                        gap_count += 1;
                        check -= 1;
                    } else {
                        break;
                    }
                }
            }

            // Unpaired candidate block at the bottom of the pane: immediately declare no open
            // menu rather than scanning upward into historical chat/transcript rows. Preserve
            // any active slash prompt found in the block (e.g. `> /model sonnet`) for mouse hover.
            // Preserve the pane's active input line (the bottom-most prompt above the block) so
            // mouse hover keeps working on `/command` typed there even when no menu pairs with it.
            for idx in (0..=i).rev() {
                let (r, ref s) = rows[idx];
                match parse_prompt_line(s, r, indicators) {
                    Some(PromptLine::Slash { anchor, .. }) => {
                        return SlashRegion::prompt_only(anchor)
                    }
                    Some(PromptLine::NonSlash) => return SlashRegion::empty(),
                    None => {}
                }
            }
            return SlashRegion::empty();
        }

        if let Some(prompt) = parse_prompt_line(slice, row_num, indicators) {
            return match prompt {
                PromptLine::Slash { anchor, .. } => SlashRegion::prompt_only(anchor),
                PromptLine::NonSlash => SlashRegion::empty(),
            };
        }

        if i == 0 {
            break;
        }
        i -= 1;
    }

    SlashRegion::empty()
}

fn scan_above<'a>(
    rows: &[(u16, RowSlice)],
    indicators: &[char],
    entries: &'a [HoverEntry],
) -> SlashRegion<'a> {
    if rows.is_empty() {
        return SlashRegion::empty();
    }

    for i in (0..rows.len()).rev() {
        let (row_num, ref slice) = rows[i];
        let Some(prompt) = parse_prompt_line(slice, row_num, indicators) else {
            continue;
        };

        let PromptLine::Slash { anchor, has_args } = prompt else {
            return SlashRegion::empty();
        };

        if has_args || i == 0 {
            return SlashRegion::prompt_only(anchor);
        }

        let mut idx = i - 1;
        let mut gap_count = 0usize;
        while is_gap_line(&rows[idx].1) {
            gap_count += 1;
            if gap_count > MAX_GAP_LINES || idx == 0 {
                return SlashRegion::prompt_only(anchor);
            }
            idx -= 1;
        }

        let Some(first_cand) = parse_menu_candidate(&rows[idx].1, rows[idx].0, indicators, entries)
        else {
            return SlashRegion::prompt_only(anchor);
        };

        let mut block = vec![first_cand];
        let mut cursor = idx;
        while cursor > 0 {
            cursor -= 1;
            let (cand_row, ref cand_slice) = rows[cursor];
            let Some(next_cand) = parse_menu_candidate(cand_slice, cand_row, indicators, entries)
            else {
                break;
            };
            if !is_aligned_neighbor(block.last().unwrap(), &next_cand) {
                break;
            }
            block.push(next_cand);
        }

        block.reverse();
        if !is_valid_menu_block(&block) {
            return SlashRegion::prompt_only(anchor);
        }

        align_menu_block_hit_start(&mut block);
        let selected_index = find_unique_indicator(&block);
        return SlashRegion {
            prompt_row: Some(anchor),
            menu_rows: block,
            selected_index,
        };
    }

    SlashRegion::empty()
}

pub(crate) fn detect_pane_slash_region<'a>(
    frame: &ScreenFrame,
    zone_idx: usize,
    rect: Rect,
    agent: &AgentTarget,
    entries: &'a [HoverEntry],
) -> SlashRegion<'a> {
    let start_row = rect.row.min(frame.rows());
    let end_row = rect.row.saturating_add(rect.height).min(frame.rows());
    let start_col = rect.col.min(frame.cols());
    let end_col = rect.col.saturating_add(rect.width).min(frame.cols());
    if start_row >= end_row || start_col >= end_col {
        return SlashRegion::empty();
    }

    let rows: Vec<(u16, RowSlice)> = (start_row..end_row)
        .map(|row| {
            (
                row,
                frame.extract_zone_row_slice(row, zone_idx, start_col, end_col),
            )
        })
        .collect();

    let profile = agent_slash_profile(agent);
    let primary = match profile.direction {
        MenuDirection::Below => scan_below(&rows, profile.indicators, entries),
        MenuDirection::Above => scan_above(&rows, profile.indicators, entries),
    };

    if !primary.menu_rows.is_empty() || !profile.allow_fallback_direction {
        return primary;
    }

    let secondary = match profile.direction {
        MenuDirection::Below => scan_above(&rows, profile.indicators, entries),
        MenuDirection::Above => scan_below(&rows, profile.indicators, entries),
    };

    if !secondary.menu_rows.is_empty() {
        secondary
    } else if primary.prompt_row.is_some() {
        primary
    } else {
        secondary
    }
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

    let region = detect_pane_slash_region(frame, focused_idx, rect, agent, entries);
    let Some(sel_idx) = region.selected_index else {
        return MenuSelection::None;
    };
    let Some(selected) = region.menu_rows.get(sel_idx) else {
        return MenuSelection::None;
    };

    match selected.entry {
        Some(entry) => MenuSelection::Matched {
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
        None => MenuSelection::Unmapped {
            row: selected.row,
            command: selected.command.clone(),
        },
    }
}

pub(crate) fn evaluate_pane_hover<'a>(
    frame: &ScreenFrame,
    zone_idx: usize,
    rect: Rect,
    agent: &AgentTarget,
    entries: &'a [HoverEntry],
    mouse_col: u16,
    mouse_row: u16,
) -> Option<RowHit<'a>> {
    let region = detect_pane_slash_region(frame, zone_idx, rect, agent, entries);

    if let Some(menu_row) = region.menu_rows.iter().find(|r| {
        r.row == mouse_row && r.hit_start_col <= mouse_col && mouse_col < r.hit_end_col
    }) {
        let entry = menu_row.entry?;
        return Some(RowHit {
            entry,
            hit_span: HitSpan {
                row: menu_row.row,
                start_col: menu_row.hit_start_col,
                end_col: menu_row.hit_end_col,
            },
            underline_span: HitSpan {
                row: menu_row.row,
                start_col: menu_row.cmd_start_col,
                end_col: menu_row.cmd_end_col,
            },
        });
    }

    if let Some(anchor) = region.prompt_row {
        if anchor.row == mouse_row {
            if let (Some((start_col, end_col)), Some(command)) =
                (anchor.cmd_span, anchor.command.as_deref())
            {
                if start_col <= mouse_col && mouse_col < end_col {
                    if let Some(entry) = entries.iter().find(|e| e.en == command) {
                        let span = HitSpan {
                            row: anchor.row,
                            start_col,
                            end_col,
                        };
                        return Some(RowHit {
                            entry,
                            hit_span: span,
                            underline_span: span,
                        });
                    }
                }
            }
        }
    }

    None
}
