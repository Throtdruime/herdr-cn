use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use hover_cn::{HoverEngine, MatchZone, Rect, ScreenFrame};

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
            "herdr_cn_{}_{}_{}",
            prefix,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn missing_or_empty_dict_dir_outputs_sync_guidance_without_embedded_entries() {
    let temp = TempDir::new("empty_dicts");
    let missing_dir = temp.path.join("does_not_exist");
    let empty_dir = temp.path.join("empty");
    fs::create_dir_all(&empty_dir).unwrap();

    let mut frame = ScreenFrame::new(100, 24);
    frame.put_str(2, 2, "Blocked");
    frame.add_zone(Rect::new(30, 0, 70, 23), MatchZone::agent("agy"));
    frame.put_str(4, 32, "/compact");

    for dir in [&missing_dir, &empty_dir] {
        let engine = HoverEngine::load_from_dir(dir);
        assert!(!engine.has_dictionaries());

        // Hovering over common host words or slash commands must NOT match any built-in/embedded entry
        let host_out = engine.evaluate_frame(&frame, 4, 2, 100);
        assert_eq!(host_out.matched_key, None);
        assert_eq!(host_out.hit_span, None);
        assert!(
            host_out.bar_text.contains("同步") && host_out.bar_text.contains("词典"),
            "expected clear sync guidance on Hover Bar, got: {:?}",
            host_out.bar_text
        );

        let agent_out = engine.evaluate_frame(&frame, 34, 4, 100);
        assert_eq!(agent_out.matched_key, None);
        assert_eq!(agent_out.hit_span, None);
        assert_eq!(agent_out.bar_text, host_out.bar_text);
    }
}

fn write_sample_dictionaries(dir: &std::path::Path) {
    let host_toml = r#"
# Host Dictionary for herdr TUI
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Worktree"
zh = "Git 独立工作树"

[[entries]]
en = "New Worktree"
zh = "新建 Git Worktree"
detail = "基于新分支创建独立工作目录，便于多任务并行开发"
usage = "prefix+shift+g"

[[entries]]
en = "Blocked"
zh = "等待人工确认"
detail = "Agent 已暂停，正在等待权限审批或问题回复"
usage = "prefix+o 跳转处理"
"#;

    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "https://antigravity.google/docs/cli/"
verified_at = "2026-11-26"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩 AGY 上下文"
detail = "将早期对话归纳为摘要以释放上下文空间，保留关键信息"
usage = "/compact"
"#;

    let claude_toml = r#"
[meta]
kind = "agent"
target = "claude"
en_doc_url = "https://code.claude.com/docs/en/"
zh_doc_url = "https://code.claude.com/docs/zh-CN/"
verified_at = "2026-11-26"

[[entries]]
en = "/compact"
en_desc_prefix = "Clear conversation history but keep a summary"
zh = "压缩 Claude 上下文"
detail = "按指定侧重点总结对话历史并清理旧消息以节省上下文"
usage = "/compact [说明]"
"#;

    fs::write(dir.join("host.toml"), host_toml).unwrap();
    fs::write(dir.join("agy.toml"), agy_toml).unwrap();
    fs::write(dir.join("claude.toml"), claude_toml).unwrap();
}

#[test]
fn match_zone_strictly_isolates_host_and_each_agent_and_prefers_longest_phrase() {
    let temp = TempDir::new("zone_isolation");
    write_sample_dictionaries(&temp.path);

    let engine = HoverEngine::load_from_dir(&temp.path);
    assert!(engine.has_dictionaries());

    // Layout:
    // cols 0..28: Host sidebar
    // cols 28..64, rows 1..23: agy terminal pane
    // cols 64..92, rows 1..23: claude terminal pane
    // cols 92..120, rows 1..23: plain bash (unbound) terminal pane
    let mut frame = ScreenFrame::new(120, 24);
    frame.add_zone(Rect::new(28, 1, 36, 22), MatchZone::agent("agy"));
    frame.add_zone(Rect::new(64, 1, 28, 22), MatchZone::agent("claude"));
    frame.add_zone(Rect::new(92, 1, 28, 22), MatchZone::unbound_pane());

    // Host sidebar content:
    frame.put_str(2, 2, "Blocked");
    frame.put_str(4, 2, "[New Worktree]");
    frame.put_str(6, 2, "[Worktree]");
    frame.put_str(8, 2, "/compact");

    // agy pane content (active Prompt Anchor):
    frame.put_str(3, 30, "Blocked");
    frame.put_str(5, 30, "> /compact");

    // claude pane content (active Prompt Anchor):
    frame.put_str(5, 66, "❯ /compact");

    // unbound bash pane content:
    frame.put_str(3, 94, "Blocked");
    frame.put_str(5, 94, "> /compact");

    // 1. Host zone matches Host Dictionary ("Blocked")
    let host_blocked = engine.evaluate_frame(&frame, 4, 2, 120);
    assert_eq!(host_blocked.matched_key.as_deref(), Some("Blocked"));
    assert_eq!(
        host_blocked.bar_text,
        "[Blocked] ｜ 等待人工确认 ｜ Agent 已暂停，正在等待权限审批或问题回复 ｜ prefix+o 跳转处理"
    );

    // 2. Longest phrase ("New Worktree") wins over sub-word ("Worktree") even when hovering "Worktree" part
    let longest_hit = engine.evaluate_frame(&frame, 9, 4, 120);
    assert_eq!(longest_hit.matched_key.as_deref(), Some("New Worktree"));
    assert_eq!(
        longest_hit.hit_span,
        Some(hover_cn::HitSpan {
            row: 4,
            start_col: 3,
            end_col: 15,
        })
    );
    let shorter_hit = engine.evaluate_frame(&frame, 5, 6, 120);
    assert_eq!(shorter_hit.matched_key.as_deref(), Some("Worktree"));

    // 3. Host zone never matches Agent Dictionary slash commands (shows idle mode status)
    let host_slash = engine.evaluate_frame(&frame, 4, 8, 120);
    assert_eq!(host_slash.matched_key, None);
    assert_eq!(host_slash.bar_text, "悬停译文：宿主+代理");

    // 4. agy pane matches agy's /compact, never claude's /compact and never Host's "Blocked"
    let agy_blocked = engine.evaluate_frame(&frame, 32, 3, 120);
    assert_eq!(agy_blocked.matched_key, None);
    assert_eq!(agy_blocked.bar_text, "悬停译文：宿主+代理");

    let agy_compact = engine.evaluate_frame(&frame, 32, 5, 120);
    assert_eq!(agy_compact.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        agy_compact.bar_text,
        "[/compact] ｜ 压缩 AGY 上下文 ｜ 将早期对话归纳为摘要以释放上下文空间，保留关键信息 ｜ /compact"
    );

    // 5. claude pane matches claude's /compact
    let claude_compact = engine.evaluate_frame(&frame, 68, 5, 120);
    assert_eq!(claude_compact.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        claude_compact.bar_text,
        "[/compact] ｜ 压缩 Claude 上下文 ｜ 按指定侧重点总结对话历史并清理旧消息以节省上下文 ｜ /compact [说明]"
    );

    // 6. Unbound terminal pane matches neither Host nor Agent dictionaries
    assert_eq!(engine.evaluate_frame(&frame, 95, 3, 120).matched_key, None);
    assert_eq!(engine.evaluate_frame(&frame, 95, 5, 120).matched_key, None);
}

#[test]
fn prevents_false_triggers_on_paths_urls_and_identifiers_while_mapping_wide_chars() {
    let temp = TempDir::new("anti_false_trigger");
    let host_toml = r#"
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Working"
zh = "Agent 正在运行"

[[entries]]
en = "Idle"
zh = "当前面板空闲"

[[entries]]
en = "Blocked"
zh = "等待人工确认"
"#;

    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "https://antigravity.google/docs/cli/"
verified_at = "2026-11-26"

[[entries]]
en = "/model"
en_desc_prefix = "Select or switch the active model"
zh = "切换当前模型"

[[entries]]
en = "/config"
en_desc_prefix = "Open interactive settings editor"
zh = "打开设置面板"

[[entries]]
en = "/plan"
en_desc_prefix = "Plan carefully before executing"
zh = "进入规划模式"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩对话上下文"
"#;

    fs::write(temp.path.join("host.toml"), host_toml).unwrap();
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    let mut frame = ScreenFrame::new(120, 24);
    frame.add_zone(Rect::new(40, 0, 80, 23), MatchZone::agent("agy"));

    // Host area: code-like identifiers & paths must NOT trigger Host Dictionary
    frame.put_str(1, 2, "Working_dir idle_timeout my-Blocked /Working Blocked/sub isWorking");
    // Host area: wide CJK prefix (7 wide chars = 14 cols) + " [Blocked]"
    frame.put_str(3, 2, "工作区状态说明 [Blocked]");

    // Agent pane: file paths, subpaths, extensions, and URLs must NOT trigger Agent Dictionary
    frame.put_str(2, 42, "Path: /model/config and ./plan and src/config and /compact.rs");
    frame.put_str(4, 42, "Docs: https://antigravity.google/plan http://127.0.0.1:8080/model");
    frame.put_str(6, 42, "let working_dir = idle_timeout; // /model-v2");
    // Agent pane: prose and isolated box lines without Prompt Anchor must NOT trigger
    frame.put_str(8, 42, "提示词示例 /compact 保留重点");
    frame.put_str(10, 42, "│/config│");
    // Agent pane: active Prompt Anchor with trailing CJK args -> only `/compact` matches
    frame.put_str(12, 42, "> /compact 保留重点");

    // Verify zero false positives across entire row 1 in Host zone
    for col in 0..40 {
        let out = engine.evaluate_frame(&frame, col, 1, 120);
        assert_eq!(
            out.matched_key, None,
            "unexpected Host false trigger at col {col}: {:?}",
            out
        );
    }

    // Verify accurate wide-char column mapping on row 3:
    // col 2 + 14 ("工作区状态说明") + 1 (' ') + 1 ('[') = col 18..25 is "Blocked"
    assert_eq!(engine.evaluate_frame(&frame, 17, 3, 120).matched_key, None);
    for col in 18..25 {
        let hit = engine.evaluate_frame(&frame, col, 3, 120);
        assert_eq!(hit.matched_key.as_deref(), Some("Blocked"), "missed at col {col}");
        assert_eq!(
            hit.hit_span,
            Some(hover_cn::HitSpan {
                row: 3,
                start_col: 18,
                end_col: 25,
            })
        );
    }
    assert_eq!(engine.evaluate_frame(&frame, 25, 3, 120).matched_key, None);

    // Verify zero false positives across rows 2, 4, 6 in Agent zone (paths, URLs, flags/hyphens)
    for row in [2, 4, 6] {
        for col in 40..120 {
            let out = engine.evaluate_frame(&frame, col, row, 120);
            assert_eq!(
                out.matched_key, None,
                "unexpected Agent false trigger at (row={row}, col={col}): {:?}",
                out
            );
        }
    }

    // Verify row 8 prose and row 10 isolated box line do NOT trigger in Agent zone
    for row in [8, 10] {
        for col in 40..120 {
            let out = engine.evaluate_frame(&frame, col, row, 120);
            assert_eq!(
                out.matched_key, None,
                "unexpected prose/isolated Agent trigger at (row={row}, col={col}): {:?}",
                out
            );
        }
    }

    // Verify row 12 active Prompt Anchor `> /compact 保留重点`:
    // col 42 is '>', col 43 is ' ', col 44..52 is "/compact", col 52+ is " 保留重点"
    assert_eq!(engine.evaluate_frame(&frame, 42, 12, 120).matched_key, None);
    assert_eq!(engine.evaluate_frame(&frame, 43, 12, 120).matched_key, None);
    for col in 44..52 {
        let hit = engine.evaluate_frame(&frame, col, 12, 120);
        assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
        assert_eq!(
            hit.hit_span,
            Some(hover_cn::HitSpan {
                row: 12,
                start_col: 44,
                end_col: 52,
            })
        );
    }
    // Trailing space & arguments after `/compact` on prompt line must NOT extend hotzone
    assert_eq!(engine.evaluate_frame(&frame, 52, 12, 120).matched_key, None);
    assert_eq!(engine.evaluate_frame(&frame, 54, 12, 120).matched_key, None);
}

#[test]
fn slash_completion_menu_row_activates_continuous_full_line_hotzone() {
    let temp = TempDir::new("menu_hotzone");
    write_sample_dictionaries(&temp.path);
    let engine = HoverEngine::load_from_dir(&temp.path);

    // 1. Bordered completion menu row inside agy pane (cols 30..110):
    // Row 4: Prompt Anchor; Row 5: col 33 is '│', cols 34..97 is interior, col 97 is '│'
    let mut bordered_frame = ScreenFrame::new(110, 20);
    bordered_frame.add_zone(Rect::new(30, 0, 80, 19), MatchZone::agent("agy"));
    bordered_frame.put_str(4, 33, "│ > /                                                           │");
    bordered_frame.put_str(
        5,
        33,
        "│ > /compact        Compact conversation history and free space │",
    );

    assert_eq!(
        engine.evaluate_frame(&bordered_frame, 32, 5, 110).matched_key,
        None
    );
    assert_eq!(
        engine.evaluate_frame(&bordered_frame, 33, 5, 110).matched_key,
        None
    ); // left '│'
    let expected_bordered_span = Some(hover_cn::HitSpan {
        row: 5,
        start_col: 34,
        end_col: 97,
    });
    for col in 34..97 {
        let hit = engine.evaluate_frame(&bordered_frame, col, 5, 110);
        assert_eq!(
            hit.matched_key.as_deref(),
            Some("/compact"),
            "bordered menu broke continuity at col {col}"
        );
        assert_eq!(hit.hit_span, expected_bordered_span);
    }
    assert_eq!(
        engine.evaluate_frame(&bordered_frame, 97, 5, 110).matched_key,
        None
    ); // right '│'
    assert_eq!(
        engine.evaluate_frame(&bordered_frame, 99, 5, 110).matched_key,
        None
    );

    // 2. Borderless completion menu row inside agy pane:
    // Row 7: Prompt Anchor; Row 8: col 34..88 has "/compact          Compact conversation history quickly"
    let mut borderless_frame = ScreenFrame::new(110, 20);
    borderless_frame.add_zone(Rect::new(30, 0, 80, 19), MatchZone::agent("agy"));
    borderless_frame.put_str(7, 34, "> /");
    borderless_frame.put_str(
        8,
        34,
        "/compact          Compact conversation history quickly",
    );

    assert_eq!(
        engine.evaluate_frame(&borderless_frame, 33, 8, 110).matched_key,
        None
    );
    let expected_borderless_span = Some(hover_cn::HitSpan {
        row: 8,
        start_col: 34,
        end_col: 88,
    });
    for col in 34..88 {
        let hit = engine.evaluate_frame(&borderless_frame, col, 8, 110);
        assert_eq!(
            hit.matched_key.as_deref(),
            Some("/compact"),
            "borderless menu broke continuity at col {col}"
        );
        assert_eq!(hit.hit_span, expected_borderless_span);
    }
    assert_eq!(
        engine.evaluate_frame(&borderless_frame, 88, 8, 110).matched_key,
        None
    );
}

#[test]
fn hover_bar_omits_empty_segments_degrades_right_to_left_and_truncates_wide_chars_safely() {
    let temp = TempDir::new("bar_degradation");
    let agy_toml = r#"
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
en = "/exit"
en_desc_prefix = "Exit the CLI"
zh = "退出当前程序"
detail = ""
usage = "/exit"

[[entries]]
en = "/clear"
zh = "清空当前屏幕"
"#;

    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    let mut frame = ScreenFrame::new(100, 12);
    frame.add_zone(Rect::new(0, 0, 100, 11), MatchZone::agent("agy"));
    frame.put_str(0, 2, "> /");
    frame.put_str(1, 2, "  /add-dir   Add a directory to the workspace");
    frame.put_str(2, 2, "  /exit      Exit the CLI");
    frame.put_str(3, 2, "  /clear     Clear the screen");

    // 1. Optional segment omission: empty `detail` omits its separator; empty `detail` + `usage` omits both
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 100).bar_text,
        "[/exit] ｜ 退出当前程序 ｜ /exit"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 3, 100).bar_text,
        "[/clear] ｜ 清空当前屏幕"
    );
    // When width cannot fit `[/exit] ｜ 退出当前程序 ｜ /exit` (32 cols), drop `usage` first -> 23 cols
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 31).bar_text,
        "[/exit] ｜ 退出当前程序"
    );

    // 2. Right-to-left whole-segment degradation on full 4-segment entry (`/add-dir`):
    // Full = 10 + 4 + 16 + 4 + 40 + 4 + 15 = 93 cols
    // Without usage = 10 + 4 + 16 + 4 + 40 = 74 cols
    // Without detail & usage = 10 + 4 + 16 = 30 cols
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 93).bar_text,
        "[/add-dir] ｜ 向工作区添加目录 ｜ 允许当前会话读写项目目录之外的指定文件夹 ｜ /add-dir <路径>"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 92).bar_text,
        "[/add-dir] ｜ 向工作区添加目录 ｜ 允许当前会话读写项目目录之外的指定文件夹"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 74).bar_text,
        "[/add-dir] ｜ 向工作区添加目录 ｜ 允许当前会话读写项目目录之外的指定文件夹"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 73).bar_text,
        "[/add-dir] ｜ 向工作区添加目录"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 30).bar_text,
        "[/add-dir] ｜ 向工作区添加目录"
    );

    // 3. Extreme narrow-screen truncation respects East Asian 2-col wide-char boundaries:
    // "[/add-dir] ｜ " is 14 cols; '向' is cols 14..16; '工' is cols 16..18
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 19).bar_text,
        "[/add-dir] ｜ 向工…"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 1, 18).bar_text,
        "[/add-dir] ｜ 向…"
    );

    // Sweep all narrow widths 0..=100 for both hit state and empty-dictionary guidance state
    let empty_engine = HoverEngine::load_from_dir(&temp.path.join("missing"));
    for cols in 0..=100u16 {
        let hit_bar = engine.evaluate_frame(&frame, 4, 1, cols).bar_text;
        assert!(
            hover_cn::display_width(&hit_bar) <= cols as usize,
            "hit bar overflowed {cols} cols: {hit_bar:?}"
        );
        assert!(!hit_bar.contains('\u{FFFD}'));
        if (1..30).contains(&cols) {
            assert!(
                hit_bar.ends_with('…'),
                "expected ellipsis at {cols} cols, got {hit_bar:?}"
            );
        }

        let empty_bar = empty_engine.evaluate_frame(&frame, 4, 1, cols).bar_text;
        assert!(
            hover_cn::display_width(&empty_bar) <= cols as usize,
            "empty-dict guidance overflowed {cols} cols: {empty_bar:?}"
        );
        assert!(!empty_bar.contains('\u{FFFD}'));
    }
}

#[test]
fn host_overlay_over_pane_and_menu_row_mentioning_longer_command_remain_accurate() {
    let temp = TempDir::new("overlay_and_menu_edge");
    let host_toml = r#"
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/#shortcuts"
zh_doc_url = "https://herdr.dev/zh-cn/docs/#shortcuts"
verified_at = "2026-11-26"

[[entries]]
en = "Reload Config"
zh = "重新加载配置"
"#;
    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/plan"
en_desc_prefix = "Plan carefully before"
zh = "进入规划模式"

[[entries]]
en = "/permissions"
en_desc_prefix = "Manage tool execution boundaries"
zh = "管理工具权限"
"#;

    fs::write(temp.path.join("host.toml"), host_toml).unwrap();
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    // 1. Menu row whose description mentions a longer slash command `/permissions`
    let mut menu_frame = ScreenFrame::new(100, 20);
    menu_frame.add_zone(Rect::new(20, 0, 80, 19), MatchZone::agent("agy"));
    menu_frame.put_str(1, 22, "│ > /                                             │");
    menu_frame.put_str(
        2,
        22,
        "│ /plan        Plan carefully before /permissions │",
    );

    // Even when hovering directly over `/permissions` inside `/plan`'s completion menu description,
    // the entire menu row (cols 23..72) must stably hit `/plan`!
    for col in 23..72 {
        let hit = engine.evaluate_frame(&menu_frame, col, 2, 100);
        assert_eq!(
            hit.matched_key.as_deref(),
            Some("/plan"),
            "menu row switched entry at col {col}: {hit:?}"
        );
    }

    // 2. Host modal popup drawn on top of the agy pane at cols 45..75, rows 4..10
    let mut overlay_frame = ScreenFrame::new(100, 20);
    overlay_frame.add_zone(Rect::new(20, 0, 80, 19), MatchZone::agent("agy"));
    overlay_frame.add_zone(Rect::new(45, 4, 30, 6), MatchZone::host());
    // Active Prompt Anchor to the left of modal, and Host option inside modal
    overlay_frame.put_str(6, 22, "> /plan");
    overlay_frame.put_str(6, 48, "[Reload Config]");

    // Inside modal (col 52, row 6) matches Host Dictionary; outside modal (col 26, row 6) matches agy
    assert_eq!(
        engine
            .evaluate_frame(&overlay_frame, 52, 6, 100)
            .matched_key
            .as_deref(),
        Some("Reload Config")
    );
    assert_eq!(
        engine
            .evaluate_frame(&overlay_frame, 26, 6, 100)
            .matched_key
            .as_deref(),
        Some("/plan")
    );
}

#[test]
fn handles_prose_vs_menu_cjk_neighbors_cell_continuations_and_toml_edge_syntax() {
    let temp = TempDir::new("review_edges");
    let host_toml = r#"
[meta]
kind = 'host'
target = 'herdr'
upstream_version = """v0.9.5"""
extra_flag = true
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = """Blocked"""
zh = '''等待人工确认'''
"#;

    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/clear"
en_desc_prefix = "Clear the screen"
zh = "清空当前屏幕"

[[entries]]
en = "/exit"
en_desc_prefix = "Exit the CLI"
zh = "退出当前程序"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation"
zh = "压缩对话上下文"

# Invalid agent entries that must be ignored rather than polluting matches or multiline bar
[[entries]]
en = "/model/config"
zh = "非法路径词条"

[[entries]]
en = "/badnl"
zh = "包含换行\n破坏单行"
"#;

    fs::write(temp.path.join("host.toml"), host_toml).unwrap();
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);
    assert!(engine.has_dictionaries());

    let mut frame = ScreenFrame::new(100, 16);
    frame.add_zone(Rect::new(25, 0, 75, 15), MatchZone::agent("AGY"));

    // 1. CJK characters directly adjacent to ASCII Host entry ("状态Blocked提示") must still match
    frame.put_str(1, 2, "状态Blocked提示");
    assert_eq!(
        engine.evaluate_frame(&frame, 7, 1, 100).matched_key.as_deref(),
        Some("Blocked")
    );

    // 2. Prose mentioning `/clear` and `/exit` followed by `"to Exit the CLI"` is NOT a menu row
    //    and MUST NOT trigger any Agent hover translation.
    frame.put_str(3, 27, "Try /clear or /exit to Exit the CLI");
    for col in 25..100 {
        assert_eq!(
            engine.evaluate_frame(&frame, col, 3, 100).matched_key,
            None,
            "prose row unexpectedly matched at col {col}"
        );
    }

    // 3. Menu row using `─` separator between command and description still activates full-row hotzone
    frame.put_str(4, 27, "> /");
    frame.put_str(5, 27, "  /compact  ─  Compact conversation history");
    for col in 29..70 {
        assert_eq!(
            engine.evaluate_frame(&frame, col, 5, 100).matched_key.as_deref(),
            Some("/compact"),
            "menu with dash separator missed at col {col}"
        );
    }

    // 4. Cell-level population where `>` occupies 1 cell without continuation followed by ` /exit`
    let mut cell_frame = ScreenFrame::new(100, 12);
    cell_frame.add_zone(Rect::new(25, 0, 75, 11), MatchZone::agent("AGY"));
    cell_frame.set_cell(7, 27, '>', false);
    cell_frame.set_cell(7, 28, ' ', false);
    for (offset, ch) in "/exit".chars().enumerate() {
        cell_frame.set_cell(7, 29 + offset as u16, ch, false);
    }
    assert_eq!(
        engine
            .evaluate_frame(&cell_frame, 30, 7, 100)
            .matched_key
            .as_deref(),
        Some("/exit")
    );

    // 5. Invalid agent entries (`/model/config`, multiline `/badnl`) are rejected at load time
    let mut invalid_frame = ScreenFrame::new(100, 12);
    invalid_frame.add_zone(Rect::new(25, 0, 75, 11), MatchZone::agent("AGY"));
    invalid_frame.put_str(9, 27, "> /model/config");
    for col in 27..50 {
        assert_eq!(
            engine.evaluate_frame(&invalid_frame, col, 9, 100).matched_key,
            None
        );
    }
    let mut invalid_nl_frame = ScreenFrame::new(100, 12);
    invalid_nl_frame.add_zone(Rect::new(25, 0, 75, 11), MatchZone::agent("AGY"));
    invalid_nl_frame.put_str(9, 27, "> /badnl");
    for col in 27..50 {
        assert_eq!(
            engine
                .evaluate_frame(&invalid_nl_frame, col, 9, 100)
                .matched_key,
            None
        );
    }
}

#[test]
fn personal_config_defaults_to_all_enabled_and_persists_isolated_from_upstream_config() {
    let temp = TempDir::new("config_isolation");
    let upstream_config = temp.path.join("config.toml");
    let upstream_original = "[general]\nprefix = \"ctrl+a\"\n";
    fs::write(&upstream_config, upstream_original).unwrap();

    let personal_config = temp.path.join(hover_cn::CONFIG_FILENAME);
    assert_eq!(hover_cn::CONFIG_FILENAME, "herdr-cn.toml");
    assert!(!personal_config.exists());

    // Missing personal config defaults to both Hover Mode channels enabled
    let default_cfg = hover_cn::HoverConfig::load(&personal_config);
    assert_eq!(default_cfg.mode(), hover_cn::HoverMode::all_enabled());
    assert!(default_cfg.host_enabled);
    assert!(default_cfg.agent_enabled);
    assert_eq!(default_cfg.sync_base_url, None);
    assert!(!personal_config.exists());

    // Saving custom config writes only to herdr-cn.toml and round-trips accurately
    let mut custom_cfg = default_cfg;
    custom_cfg.host_enabled = true;
    custom_cfg.agent_enabled = false;
    custom_cfg.toggle_key = "H".to_string();
    custom_cfg.sync_key = "U".to_string();
    custom_cfg.sync_base_url = Some("https://mirror.example.com/herdr-cn/dicts".to_string());
    custom_cfg.save(&personal_config).expect("save personal config");

    assert!(personal_config.exists());
    // Upstream config.toml must remain completely untouched
    assert_eq!(
        fs::read_to_string(&upstream_config).unwrap(),
        upstream_original
    );

    let reloaded = hover_cn::HoverConfig::load(&personal_config);
    assert_eq!(reloaded, custom_cfg);
    assert_eq!(reloaded.mode(), hover_cn::HoverMode::host_only());
}

#[test]
fn hover_mode_cycles_four_states_persists_shields_disabled_zone_and_collapses_bar_height() {
    let temp = TempDir::new("hover_mode_four_states");
    let config_path = temp.path.join(hover_cn::CONFIG_FILENAME);
    let dict_dir = temp.path.join("dicts");
    fs::create_dir_all(&dict_dir).unwrap();
    write_sample_dictionaries(&dict_dir);

    let mut frame = ScreenFrame::new(100, 12);
    frame.add_zone(Rect::new(30, 0, 70, 11), MatchZone::agent("agy"));
    frame.put_str(2, 2, "Blocked");
    frame.put_str(4, 32, "> /compact");

    let mut engine = HoverEngine::new(config_path.clone(), dict_dir.clone());

    // State 1: All enabled (default) -> bar_height = 1, both zones match, idle shows mode status
    assert_eq!(engine.mode(), hover_cn::HoverMode::all_enabled());
    assert_eq!(engine.bar_height(), 1);
    let hit_host = engine.evaluate_frame(&frame, 4, 2, 100);
    assert_eq!(hit_host.bar_height, 1);
    assert_eq!(hit_host.matched_key.as_deref(), Some("Blocked"));
    let hit_agent = engine.evaluate_frame(&frame, 34, 4, 100);
    assert_eq!(hit_agent.bar_height, 1);
    assert_eq!(hit_agent.matched_key.as_deref(), Some("/compact"));
    let idle_all = engine.evaluate_frame(&frame, 0, 0, 100);
    assert_eq!(idle_all.bar_height, 1);
    assert_eq!(idle_all.matched_key, None);
    assert_eq!(idle_all.bar_text, "悬停译文：宿主+代理");

    // State 2: Cycle -> Host only (persisted), Agent zone strictly shielded
    assert_eq!(
        engine.cycle_mode().unwrap(),
        hover_cn::HoverMode::host_only()
    );
    assert_eq!(engine.bar_height(), 1);
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 100).matched_key.as_deref(),
        Some("Blocked")
    );
    let shielded_agent = engine.evaluate_frame(&frame, 34, 4, 100);
    assert_eq!(shielded_agent.bar_height, 1);
    assert_eq!(shielded_agent.matched_key, None);
    assert_eq!(shielded_agent.bar_text, "悬停译文：仅宿主");
    // Reloading a fresh engine restores host_only from herdr-cn.toml
    let restored = HoverEngine::new(config_path.clone(), dict_dir.clone());
    assert_eq!(restored.mode(), hover_cn::HoverMode::host_only());

    // State 3: Cycle -> Agent only (persisted), Host zone strictly shielded
    assert_eq!(
        engine.cycle_mode().unwrap(),
        hover_cn::HoverMode::agent_only()
    );
    assert_eq!(engine.bar_height(), 1);
    let shielded_host = engine.evaluate_frame(&frame, 4, 2, 100);
    assert_eq!(shielded_host.bar_height, 1);
    assert_eq!(shielded_host.matched_key, None);
    assert_eq!(shielded_host.bar_text, "悬停译文：仅代理");
    assert_eq!(
        engine
            .evaluate_frame(&frame, 34, 4, 100)
            .matched_key
            .as_deref(),
        Some("/compact")
    );

    // State 4: Cycle -> All disabled (persisted), bar_height collapses to 0 and bar_text is empty
    assert_eq!(
        engine.cycle_mode().unwrap(),
        hover_cn::HoverMode::all_disabled()
    );
    assert_eq!(engine.bar_height(), 0);
    let off_host = engine.evaluate_frame(&frame, 4, 2, 100);
    assert_eq!(off_host.bar_height, 0);
    assert_eq!(off_host.matched_key, None);
    assert_eq!(off_host.bar_text, "");
    let off_agent = engine.evaluate_frame(&frame, 34, 4, 100);
    assert_eq!(off_agent.bar_height, 0);
    assert_eq!(off_agent.matched_key, None);
    assert_eq!(off_agent.bar_text, "");
    // Even with empty dictionaries, all-disabled still collapses height to 0
    let empty_off = HoverEngine::new(config_path.clone(), temp.path.join("no_dicts"));
    assert_eq!(empty_off.bar_height(), 0);
    assert_eq!(empty_off.evaluate_frame(&frame, 4, 2, 100).bar_height, 0);
    assert_eq!(empty_off.evaluate_frame(&frame, 4, 2, 100).bar_text, "");

    // State 5: Cycle -> wraps back to All enabled (persisted)
    assert_eq!(
        engine.cycle_mode().unwrap(),
        hover_cn::HoverMode::all_enabled()
    );
    assert_eq!(engine.bar_height(), 1);
    assert_eq!(
        HoverEngine::new(config_path, dict_dir).mode(),
        hover_cn::HoverMode::all_enabled()
    );
}

struct MockRemoteFetcher {
    responses: HashMap<String, Result<String, String>>,
    requested_urls: Mutex<Vec<String>>,
}

impl MockRemoteFetcher {
    fn new(responses: HashMap<String, Result<String, String>>) -> Self {
        Self {
            responses,
            requested_urls: Mutex::new(Vec::new()),
        }
    }

    fn requested(&self) -> Vec<String> {
        self.requested_urls.lock().unwrap().clone()
    }
}

impl hover_cn::RemoteFetcher for MockRemoteFetcher {
    fn fetch_text(&self, url: &str) -> Result<String, String> {
        self.requested_urls.lock().unwrap().push(url.to_string());
        match self.responses.get(url) {
            Some(Ok(body)) => Ok(body.clone()),
            Some(Err(err)) => Err(err.clone()),
            None => Err(format!("mock 404 for {url}")),
        }
    }
}

#[test]
fn remote_sync_supports_default_repo_and_custom_mirror_and_hot_reloads_immediately() {
    let temp = TempDir::new("remote_sync_ok");
    let config_path = temp.path.join(hover_cn::CONFIG_FILENAME);
    let dict_dir = temp.path.join("dicts");

    let mut frame = ScreenFrame::new(100, 12);
    frame.add_zone(Rect::new(30, 0, 70, 11), MatchZone::agent("agy"));
    frame.put_str(2, 2, "Blocked");
    frame.put_str(4, 32, "> /compact");

    // 1. Start with empty local cache -> sync from default public repo base URL
    let mut engine = HoverEngine::new(config_path.clone(), dict_dir.clone());
    assert!(!engine.has_dictionaries());

    let host_v1 = r#"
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
"#;
    let agy_v1 = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/compact"
zh = "压缩对话上下文"
"#;

    let default_base = hover_cn::DEFAULT_SYNC_BASE_URL;
    let mut default_responses = HashMap::new();
    default_responses.insert(
        format!("{default_base}/manifest.txt"),
        Ok("# public repo manifest\nhost.toml\nagy.toml\n".to_string()),
    );
    default_responses.insert(format!("{default_base}/host.toml"), Ok(host_v1.to_string()));
    default_responses.insert(format!("{default_base}/agy.toml"), Ok(agy_v1.to_string()));
    let default_fetcher = MockRemoteFetcher::new(default_responses);

    let report = engine
        .sync_dictionaries_with(&default_fetcher)
        .expect("default sync should succeed");
    assert_eq!(report.base_url, default_base);
    assert_eq!(
        report.synced_files,
        vec!["host.toml".to_string(), "agy.toml".to_string()]
    );
    assert_eq!(report.entry_count, 2);
    assert!(dict_dir.join("host.toml").exists());
    assert!(dict_dir.join("agy.toml").exists());
    // Immediately hot-reloaded in memory without restarting engine
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 100).bar_text,
        "[Blocked] ｜ 等待人工确认"
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 34, 4, 100).bar_text,
        "[/compact] ｜ 压缩对话上下文"
    );

    // 2. Configure custom mirror prefix in herdr-cn.toml (with trailing slash) and sync updated translation
    let mut cfg = hover_cn::HoverConfig::load(&config_path);
    cfg.sync_base_url = Some("https://mirror.example.cn/herdr-cn/dicts/".to_string());
    cfg.save(&config_path).unwrap();

    let host_v2 = r#"
[meta]
kind = "host"
target = "herdr"
upstream_version = "v0.9.5"
en_doc_url = "https://herdr.dev/docs/"
zh_doc_url = "https://herdr.dev/zh-cn/docs/"
verified_at = "2026-11-26"

[[entries]]
en = "Blocked"
zh = "等待授权或回复"
"#;

    let mut mirror_responses = HashMap::new();
    mirror_responses.insert(
        "https://mirror.example.cn/herdr-cn/dicts/manifest.txt".to_string(),
        Ok("host.toml\n".to_string()),
    );
    mirror_responses.insert(
        "https://mirror.example.cn/herdr-cn/dicts/host.toml".to_string(),
        Ok(host_v2.to_string()),
    );
    let mirror_fetcher = MockRemoteFetcher::new(mirror_responses);

    // Existing engine picks up updated sync_base_url from herdr-cn.toml mid-session without restart
    let mirror_report = engine
        .sync_dictionaries_with(&mirror_fetcher)
        .expect("mirror sync should succeed");
    assert_eq!(
        mirror_report.base_url,
        "https://mirror.example.cn/herdr-cn/dicts"
    );
    assert_eq!(mirror_report.synced_files, vec!["host.toml".to_string()]);
    assert!(
        mirror_fetcher
            .requested()
            .iter()
            .all(|u| u.starts_with("https://mirror.example.cn/herdr-cn/dicts/"))
    );
    // Updated host.toml is immediately active while local agy.toml is preserved
    assert!(dict_dir.join("agy.toml").exists());
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 100).bar_text,
        "[Blocked] ｜ 等待授权或回复"
    );

    // 3. CLI sync entry supports explicit base_url override
    let mut cli_responses = HashMap::new();
    cli_responses.insert(
        "https://override.example.org/dicts/manifest.txt".to_string(),
        Ok("host.toml\nagy.toml\n".to_string()),
    );
    cli_responses.insert(
        "https://override.example.org/dicts/host.toml".to_string(),
        Ok(host_v1.to_string()),
    );
    cli_responses.insert(
        "https://override.example.org/dicts/agy.toml".to_string(),
        Ok(agy_v1.to_string()),
    );
    let cli_fetcher = MockRemoteFetcher::new(cli_responses);
    let cli_report = hover_cn::run_sync_cli_with(
        &config_path,
        &dict_dir,
        Some("https://override.example.org/dicts/"),
        &cli_fetcher,
    )
    .expect("cli sync should succeed");
    assert_eq!(cli_report.base_url, "https://override.example.org/dicts");
    assert_eq!(cli_report.synced_files.len(), 2);
    assert!(dict_dir.join("agy.toml").exists());
}

#[test]
fn remote_sync_failure_preserves_existing_local_cache_and_in_memory_dictionaries() {
    let temp = TempDir::new("remote_sync_rollback");
    let config_path = temp.path.join(hover_cn::CONFIG_FILENAME);
    let dict_dir = temp.path.join("dicts");
    fs::create_dir_all(&dict_dir).unwrap();
    write_sample_dictionaries(&dict_dir);

    let orig_host = fs::read_to_string(dict_dir.join("host.toml")).unwrap();
    let orig_agy = fs::read_to_string(dict_dir.join("agy.toml")).unwrap();

    let mut frame = ScreenFrame::new(100, 12);
    frame.add_zone(Rect::new(30, 0, 70, 11), MatchZone::agent("agy"));
    frame.put_str(2, 2, "Blocked");
    frame.put_str(4, 32, "> /compact");

    let mut engine = HoverEngine::new(config_path, dict_dir.clone());
    let base = hover_cn::DEFAULT_SYNC_BASE_URL;

    // Case 1: Network failure on manifest
    let net_err_fetcher = MockRemoteFetcher::new(HashMap::from([(
        format!("{base}/manifest.txt"),
        Err("connection timed out".to_string()),
    )]));
    let err1 = engine
        .sync_dictionaries_with(&net_err_fetcher)
        .expect_err("network failure must return Err");
    assert!(
        err1.contains("connection timed out"),
        "expected clear error message, got: {err1}"
    );

    // Case 2: Partial failure (host.toml ok, agy.toml 503)
    let partial_fetcher = MockRemoteFetcher::new(HashMap::from([
        (
            format!("{base}/manifest.txt"),
            Ok("host.toml\nagy.toml\n".to_string()),
        ),
        (format!("{base}/host.toml"), Ok(orig_host.clone())),
        (
            format!("{base}/agy.toml"),
            Err("HTTP 503 Service Unavailable".to_string()),
        ),
    ]));
    let err2 = engine
        .sync_dictionaries_with(&partial_fetcher)
        .expect_err("partial failure must return Err");
    assert!(
        err2.contains("503"),
        "expected clear partial failure error, got: {err2}"
    );

    // Case 3: Corrupted / HTML error page payload instead of valid TOML
    let html_fetcher = MockRemoteFetcher::new(HashMap::from([
        (format!("{base}/manifest.txt"), Ok("host.toml\n".to_string())),
        (
            format!("{base}/host.toml"),
            Ok("<html><body>502 Bad Gateway</body></html>".to_string()),
        ),
    ]));
    let err3 = engine
        .sync_dictionaries_with(&html_fetcher)
        .expect_err("invalid dictionary payload must be rejected");
    assert!(!err3.is_empty());

    // Case 4: Path traversal filename in manifest must be rejected
    let traversal_fetcher = MockRemoteFetcher::new(HashMap::from([(
        format!("{base}/manifest.txt"),
        Ok("../escape.toml\n".to_string()),
    )]));
    let err4 = engine
        .sync_dictionaries_with(&traversal_fetcher)
        .expect_err("path traversal manifest entry must be rejected");
    assert!(!err4.is_empty());

    // Local cache files and in-memory matches must remain completely intact after all failures
    assert_eq!(fs::read_to_string(dict_dir.join("host.toml")).unwrap(), orig_host);
    assert_eq!(fs::read_to_string(dict_dir.join("agy.toml")).unwrap(), orig_agy);
    assert_eq!(
        engine.evaluate_frame(&frame, 4, 2, 100).matched_key.as_deref(),
        Some("Blocked")
    );
    assert_eq!(
        engine.evaluate_frame(&frame, 34, 4, 100).matched_key.as_deref(),
        Some("/compact")
    );
}

#[test]
fn self_update_interception_sync_cli_args_default_keys_and_live_reload_work() {
    // 1. Default prefix keys avoid upstream herdr v0.9.5 focus_pane_left (prefix+h)
    assert_eq!(hover_cn::DEFAULT_TOGGLE_KEY, "t");
    assert_eq!(hover_cn::DEFAULT_SYNC_KEY, "S");

    // 2. Self-update interception message keeps upstream clean formatting prefix and points to custom repo
    let msg = hover_cn::blocked_self_update_message()
        .expect("herdr-cn must intercept official self-update");
    assert!(
        msg.starts_with("self-update is disabled"),
        "expected upstream-compatible disabled prefix, got: {msg}"
    );
    assert!(msg.contains(hover_cn::CN_REPO_RELEASES_URL));
    assert!(msg.contains("herdr sync-dicts"));

    // 3. CLI sync-dicts argument execution: --help, default sync, --url override, invalid flag
    let temp = TempDir::new("sync_cli_args");
    let config_path = temp.path.join(hover_cn::CONFIG_FILENAME);
    let dict_dir = temp.path.join("dicts");
    let host_toml = r#"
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
"#;
    let custom_url = "https://mirror.example.org/custom-dicts";
    let fetcher = MockRemoteFetcher::new(HashMap::from([
        (
            format!("{}/manifest.txt", hover_cn::DEFAULT_SYNC_BASE_URL),
            Ok("host.toml\n".to_string()),
        ),
        (
            format!("{}/host.toml", hover_cn::DEFAULT_SYNC_BASE_URL),
            Ok(host_toml.to_string()),
        ),
        (
            format!("{custom_url}/manifest.txt"),
            Ok("host.toml\n".to_string()),
        ),
        (
            format!("{custom_url}/host.toml"),
            Ok(host_toml.to_string()),
        ),
    ]));

    let help_out = hover_cn::execute_sync_dicts_args_with(
        &["--help".to_string()],
        &config_path,
        &dict_dir,
        &fetcher,
    );
    assert_eq!(help_out.exit_code, 0);
    assert!(help_out.message.contains("herdr sync-dicts"));

    let bad_out = hover_cn::execute_sync_dicts_args_with(
        &["--unknown".to_string()],
        &config_path,
        &dict_dir,
        &fetcher,
    );
    assert_eq!(bad_out.exit_code, 2);
    assert!(bad_out.message.contains("--unknown"));

    let ok_out = hover_cn::execute_sync_dicts_args_with(
        &["--url".to_string(), custom_url.to_string()],
        &config_path,
        &dict_dir,
        &fetcher,
    );
    assert_eq!(ok_out.exit_code, 0, "sync failed: {}", ok_out.message);
    assert!(ok_out.message.contains("1"));
    assert!(dict_dir.join("host.toml").exists());

    // 4. Configured prefix keys support shift+x normalization cleanly on HoverEngine
    let mut edited = hover_cn::HoverConfig::load(&config_path);
    edited.toggle_key = "shift+t".to_string();
    edited.sync_key = "shift+s".to_string();
    edited.save(&config_path).unwrap();

    let engine = HoverEngine::new(config_path, dict_dir);
    assert!(engine.matches_toggle_key("T"));
    assert!(engine.matches_sync_key("S"));
    assert!(!engine.matches_toggle_key("t"));
    assert_eq!(hover_cn::truncate_to_cols("中文悬停释义", 5), "中文…");
}

fn load_committed_dicts(required_file: &str) -> HoverEngine {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("workspace root");
    let dicts_dir = repo_root.join("dicts");
    assert!(
        dicts_dir.join(required_file).is_file(),
        "dicts/{required_file} must exist"
    );
    let engine = HoverEngine::load_from_dir(&dicts_dir);
    assert!(engine.has_dictionaries());
    engine
}

#[test]
fn committed_host_dictionary_loads_cleanly_and_matches_real_tui_elements() {
    const SCREEN_WIDTH: u16 = 100;
    let engine = load_committed_dicts("host.toml");

    let mut frame = ScreenFrame::new(SCREEN_WIDTH, 12);
    let samples = [
        (0u16, " spaces", 2u16, "spaces"),
        (1u16, " ● blocked", 4u16, "blocked"),
        (2u16, " PREFIX  esc cancel  ctrl+b send prefix ", 3u16, "PREFIX"),
        (3u16, " prefix+g session navigator", 14u16, "session navigator"),
        (4u16, " ▸ distinct symbols  × ◐ ✓ ○ ·", 6u16, "distinct symbols"),
        (5u16, " New worktree", 4u16, "New worktree"),
        (6u16, " Close workspace?", 4u16, "Close workspace?"),
        (7u16, " ↵ delete anyway ", 4u16, "↵ delete anyway"),
        (8u16, " worktree/feat-x", 3u16, "worktree/"),
        (9u16, " ! auth", 3u16, "! auth"),
    ];

    for (row, line, col, expected_key) in samples {
        frame.put_str(row, 0, line);
        let out = engine.evaluate_frame(&frame, col, row, SCREEN_WIDTH);
        assert_eq!(
            out.matched_key.as_deref(),
            Some(expected_key),
            "expected {expected_key:?} on row {row} ({line:?}), got {:?}",
            out.matched_key
        );
        assert!(
            out.bar_text.starts_with(&format!("[{expected_key}] ｜ ")),
            "unexpected bar text for {expected_key:?}: {:?}",
            out.bar_text
        );
    }
}

fn assert_committed_agent_slash_menu(
    dict_file: &str,
    agent_kind: &str,
    rows: &[(u16, &str)],
    probes: &[(u16, u16, Option<&str>)],
) {
    const SCREEN_WIDTH: u16 = 120;
    let engine = load_committed_dicts(dict_file);

    let mut frame = ScreenFrame::new(SCREEN_WIDTH, 12);
    frame.add_zone(Rect::new(0, 0, SCREEN_WIDTH, 12), MatchZone::agent(agent_kind));
    for &(row, line) in rows {
        frame.put_str(row, 0, line);
    }

    for &(row, col, expected) in probes {
        let out = engine.evaluate_frame(&frame, col, row, SCREEN_WIDTH);
        assert_eq!(
            out.matched_key.as_deref(),
            expected,
            "{dict_file}: row {row} col {col} expected {expected:?}, got {:?}",
            out.matched_key
        );
    }
}

#[test]
fn committed_agy_dictionary_loads_cleanly_and_matches_builtin_slash_menu() {
    assert_committed_agent_slash_menu(
        "agy.toml",
        "agy",
        &[
            (0, "> /"),
            (1, "  /add-dir   Add a directory path to the active workspace."),
            (2, "  /compact   Summarize the conversation so far into a checkpoint."),
            (3, "  /effort    Set or inspect the active model's reasoning effort level."),
            (4, "  /quit"),
            // User custom skill must NOT match
            (5, "  /my-custom-skill   Custom user skill description"),
        ],
        &[
            (1, 25, Some("/add-dir")),
            (2, 30, Some("/compact")),
            (3, 28, Some("/effort")),
            (4, 4, Some("/quit")),
            (5, 6, None),
        ],
    );
}

#[test]
fn committed_claude_dictionary_loads_cleanly_and_matches_builtin_slash_menu() {
    assert_committed_agent_slash_menu(
        "claude.toml",
        "claude",
        &[
            (0, "❯ /"),
            (1, "  /add-dir   Add a working directory"),
            (2, "  /compact   Free up context by summarizing the conversation so far"),
            (3, "  /effort    Set the model's effort level"),
            (4, "  /quit"),
            // Removed commands and user custom skills must NOT match
            (5, "  /my-custom-skill   Custom user skill description"),
            (6, "  /vim               Removed command"),
        ],
        &[
            (1, 25, Some("/add-dir")),
            (2, 30, Some("/compact")),
            (3, 28, Some("/effort")),
            (4, 4, Some("/quit")),
            (5, 6, None),
            (6, 4, None),
        ],
    );
}

#[test]
fn committed_codex_dictionary_loads_cleanly_and_matches_builtin_slash_menu() {
    assert_committed_agent_slash_menu(
        "codex.toml",
        "codex",
        &[
            (0, "  /model                 choose what model and reasoning effort to use"),
            (1, "  /compact               summarize conversation to prevent hitting the context limit"),
            (2, "  /permissions           choose what Codex is allowed to do"),
            (3, "  /setup-default-sandbox set up elevated agent sandbox"),
            (4, "  /quit"),
            // Custom prompts, user skills, and internal debug commands must NOT match
            (5, "  /prompts:deploy        Custom user prompt"),
            (6, "  /my-custom-skill       Custom user skill description"),
            (7, "  /debug-m-drop          DO NOT USE"),
            (9, "› /"),
        ],
        &[
            (0, 35, Some("/model")),
            (1, 40, Some("/compact")),
            (2, 35, Some("/permissions")),
            (3, 35, Some("/setup-default-sandbox")),
            (4, 4, Some("/quit")),
            (5, 6, None),
            (6, 6, None),
            (7, 6, None),
        ],
    );
}

#[test]
fn hover_underline_span_covers_only_exact_source_token_for_host_and_slash_menu_rows() {
    let temp = TempDir::new("underline_span");
    write_sample_dictionaries(&temp.path);
    let mut engine = HoverEngine::load_from_dir(&temp.path);

    let mut frame = ScreenFrame::new(110, 20);
    frame.add_zone(Rect::new(30, 0, 80, 19), MatchZone::agent("agy"));

    // Host sidebar entries (including wide CJK prefix before token)
    frame.put_str(2, 2, "[New Worktree]");
    frame.put_str(4, 2, "状态 [Blocked]");

    // Bordered slash completion menu row inside agy pane (cols 30..110):
    // Row 4: Prompt Anchor; Row 5: col 33: '│', col 34: ' ', col 35: '>', col 36: ' ', col 37..45: "/compact"
    frame.put_str(
        4,
        33,
        "│ > /                                                           │",
    );
    frame.put_str(
        5,
        33,
        "│ > /compact        Compact conversation history and free space │",
    );

    // 1. Host entry: underline_span covers only "New Worktree" (cols 3..15), excluding '[' and ']'
    let host_phrase = engine.evaluate_frame(&frame, 9, 2, 110);
    assert_eq!(host_phrase.matched_key.as_deref(), Some("New Worktree"));
    assert_eq!(
        host_phrase.underline_span,
        Some(hover_cn::HitSpan {
            row: 2,
            start_col: 3,
            end_col: 15,
        })
    );

    // Host entry after wide CJK chars: col 2 + 4 ("状态") + 1 (' ') + 1 ('[') = col 8..15: "Blocked"
    let host_wide = engine.evaluate_frame(&frame, 10, 4, 110);
    assert_eq!(host_wide.matched_key.as_deref(), Some("Blocked"));
    assert_eq!(
        host_wide.underline_span,
        Some(hover_cn::HitSpan {
            row: 4,
            start_col: 8,
            end_col: 15,
        })
    );

    // 2. Bordered slash menu row: full-row hit_span (34..97), but underline_span is ONLY "/compact" (37..45)
    let expected_bordered_underline = Some(hover_cn::HitSpan {
        row: 5,
        start_col: 37,
        end_col: 45,
    });
    for col in 34..97 {
        let hit = engine.evaluate_frame(&frame, col, 5, 110);
        assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
        assert_eq!(
            hit.hit_span,
            Some(hover_cn::HitSpan {
                row: 5,
                start_col: 34,
                end_col: 97,
            })
        );
        assert_eq!(
            hit.underline_span, expected_bordered_underline,
            "bordered menu underline must stay on /compact token when hovering col {col}"
        );
    }

    // 3. Borderless slash menu row: full-row hit_span (34..88), underline_span is ONLY "/compact" (34..42)
    let mut borderless_frame = ScreenFrame::new(110, 20);
    borderless_frame.add_zone(Rect::new(30, 0, 80, 19), MatchZone::agent("agy"));
    borderless_frame.put_str(7, 34, "> /");
    borderless_frame.put_str(
        8,
        34,
        "/compact          Compact conversation history quickly",
    );
    let expected_borderless_underline = Some(hover_cn::HitSpan {
        row: 8,
        start_col: 34,
        end_col: 42,
    });
    for col in 34..88 {
        let hit = engine.evaluate_frame(&borderless_frame, col, 8, 110);
        assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
        assert_eq!(
            hit.hit_span,
            Some(hover_cn::HitSpan {
                row: 8,
                start_col: 34,
                end_col: 88,
            })
        );
        assert_eq!(
            hit.underline_span, expected_borderless_underline,
            "borderless menu underline must stay on /compact token when hovering col {col}"
        );
    }

    // 4. Active Prompt Anchor input line: underline_span == hit_span == cols 36..44, prose row above does NOT match
    let mut prompt_frame = ScreenFrame::new(110, 20);
    prompt_frame.add_zone(Rect::new(30, 0, 80, 19), MatchZone::agent("agy"));
    prompt_frame.put_str(8, 34, "提示词示例 /compact 保留重点");
    prompt_frame.put_str(10, 34, "> /compact 保留重点");
    assert_eq!(
        engine.evaluate_frame(&prompt_frame, 48, 8, 110).underline_span,
        None
    );
    let prompt_hit = engine.evaluate_frame(&prompt_frame, 38, 10, 110);
    assert_eq!(prompt_hit.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        prompt_hit.underline_span,
        Some(hover_cn::HitSpan {
            row: 10,
            start_col: 36,
            end_col: 44,
        })
    );

    // 5. Idle / zero-width / disabled mode / empty dict all return underline_span = None
    assert_eq!(engine.evaluate_frame(&frame, 0, 0, 110).underline_span, None);
    assert_eq!(engine.evaluate_frame(&frame, 9, 2, 0).underline_span, None);

    engine
        .set_mode(hover_cn::HoverMode::host_only())
        .expect("set host_only");
    assert_eq!(
        engine.evaluate_frame(&frame, 60, 5, 110).underline_span,
        None
    );

    engine
        .set_mode(hover_cn::HoverMode::all_disabled())
        .expect("set all_disabled");
    assert_eq!(
        engine.evaluate_frame(&frame, 9, 2, 110).underline_span,
        None
    );

    let empty_engine = HoverEngine::load_from_dir(&temp.path.join("missing"));
    assert_eq!(
        empty_engine.evaluate_frame(&frame, 9, 2, 110).underline_span,
        None
    );
}

#[test]
fn focused_menu_selection_detects_indicator_in_agy_claude_and_codex_layouts() {
    let temp = TempDir::new("menu_sel_indicators");
    write_sample_dictionaries(&temp.path);
    let codex_toml = r#"
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex/blob/main/codex-rs/tui/src/slash_command.rs"
zh_doc_url = "https://learn.chatgpt.com/zh-Hans/docs"
verified_at = "2026-11-27"

[[entries]]
en = "/model"
en_desc_prefix = "choose what model and reasoning effort to use"
zh = "切换 Codex 模型"
detail = "选择推理模型与思考强度"
usage = "/model"

[[entries]]
en = "/compact"
en_desc_prefix = "summarize conversation to prevent"
zh = "压缩 Codex 上下文"
"#;
    fs::write(temp.path.join("codex.toml"), codex_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    // 1. agy bordered popup below `> /` prompt: first item selected via `>`
    let mut agy_frame = ScreenFrame::new(110, 20);
    agy_frame.add_focused_zone(Rect::new(20, 0, 90, 19), MatchZone::agent("agy"));
    agy_frame.put_str(8, 24, "│ > /                                                           │");
    agy_frame.put_str(9, 24, "├───────────────────────────────────────────────────────────────┤");
    agy_frame.put_str(
        10,
        24,
        "│ > /compact        Compact conversation history and free space │",
    );
    agy_frame.put_str(
        11,
        24,
        "│   /my-skill       Run custom workspace skill                  │",
    );
    match engine.evaluate_focused_menu(&agy_frame, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 10);
            assert_eq!(command, "/compact");
            assert_eq!(output.bar_height, 1);
            assert_eq!(output.matched_key.as_deref(), Some("/compact"));
            assert_eq!(output.hit_span, None);
            assert_eq!(output.underline_span, None);
            assert!(output.bar_text.contains("压缩 AGY 上下文"));
        }
        other => panic!("expected Matched for agy indicator row, got: {other:?}"),
    }

    // 2. claude borderless menu below `❯ /` prompt: second item selected via `❯`
    let mut claude_frame = ScreenFrame::new(110, 20);
    claude_frame.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("claude"));
    claude_frame.put_str(10, 2, "❯\u{00a0}/");
    claude_frame.put_str(11, 2, "────────────────────────────────────────────────────────");
    claude_frame.put_str(12, 2, "  /my-skill    Custom local skill");
    claude_frame.put_str(
        13,
        2,
        "❯ /compact     Clear conversation history but keep a summary",
    );
    match engine.evaluate_focused_menu(&claude_frame, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 13);
            assert_eq!(command, "/compact");
            assert_eq!(output.underline_span, None);
            assert!(output.bar_text.contains("压缩 Claude 上下文"));
        }
        other => panic!("expected Matched for claude indicator row, got: {other:?}"),
    }

    // 3. codex menu above `› /` prompt: first item selected via `›`
    let mut codex_frame = ScreenFrame::new(110, 20);
    codex_frame.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("codex"));
    codex_frame.put_str(
        12,
        2,
        "› /model       choose what model and reasoning effort to use",
    );
    codex_frame.put_str(
        13,
        2,
        "  /compact     summarize conversation to prevent hitting limit",
    );
    codex_frame.put_str(15, 2, "› /");
    match engine.evaluate_focused_menu(&codex_frame, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 12);
            assert_eq!(command, "/model");
            assert_eq!(output.underline_span, None);
            assert!(output.bar_text.contains("切换 Codex 模型"));
        }
        other => panic!("expected Matched for codex indicator row, got: {other:?}"),
    }
}

#[test]
fn focused_menu_selection_ignores_color_styles_and_themes_without_indicator() {
    let temp = TempDir::new("menu_sel_no_style_guessing");
    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩 AGY 上下文"

[[entries]]
en = "/clear"
en_desc_prefix = "Clear the terminal"
zh = "清空终端画面"

[[entries]]
en = "/help"
en_desc_prefix = "Open the help panel"
zh = "打开帮助面板"
"#;
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    let bg_hi = hover_cn::CellStyle::default().with_bg(hover_cn::CellColor::Indexed(238));
    let rev_hi = hover_cn::CellStyle::default().with_modifiers(hover_cn::CellStyle::REVERSED);
    let fg_dim = hover_cn::CellStyle::default().with_fg(hover_cn::CellColor::Indexed(8));
    let fg_cyan = hover_cn::CellStyle::default().with_fg(hover_cn::CellColor::Indexed(6));
    let bold_hi = hover_cn::CellStyle::default().with_modifiers(hover_cn::CellStyle::BOLD);

    // 1. Style-only highlights (bg, reversed, fg, bold, dim-contrast) WITHOUT indicator MUST return None
    for (label, hi_style, base_style) in [
        ("bg", bg_hi, hover_cn::CellStyle::default()),
        ("reversed", rev_hi, hover_cn::CellStyle::default()),
        ("fg", fg_cyan, fg_dim),
        ("bold", bold_hi, hover_cn::CellStyle::default()),
        (
            "dim-contrast",
            hover_cn::CellStyle::default(),
            hover_cn::CellStyle::default().with_modifiers(hover_cn::CellStyle::DIM),
        ),
    ] {
        let mut frame = ScreenFrame::new(100, 16);
        frame.add_focused_zone(Rect::new(0, 0, 100, 15), MatchZone::agent("agy"));
        frame.put_str(3, 2, "> /");
        frame.put_str(4, 2, "────────────────────────────────────");
        frame.put_str_styled(5, 2, "  /compact   Compact conversation history", base_style);
        frame.put_str_styled(6, 2, "  /clear     Clear the terminal          ", hi_style);
        frame.put_str_styled(7, 2, "  /help      Open the help panel", base_style);
        assert_eq!(
            engine.evaluate_focused_menu(&frame, 100),
            hover_cn::MenuSelection::None,
            "style-only highlight ({label}) without indicator must NOT trigger"
        );
    }

    // 2. Arbitrary terminal theme (dark/light/high-contrast bg/fg) has ZERO effect when indicator is present
    let theme_base = hover_cn::CellStyle::default()
        .with_fg(hover_cn::CellColor::Rgb(205, 214, 244))
        .with_bg(hover_cn::CellColor::Rgb(30, 30, 46));
    let theme_other = hover_cn::CellStyle::default()
        .with_fg(hover_cn::CellColor::Rgb(249, 226, 175))
        .with_bg(hover_cn::CellColor::Rgb(69, 71, 90));
    let mut themed = ScreenFrame::new(100, 16);
    themed.add_focused_zone(Rect::new(0, 0, 100, 15), MatchZone::agent("agy"));
    for r in 0..15 {
        for c in 0..100 {
            themed.set_cell_styled(r, c, ' ', false, theme_base);
        }
    }
    themed.put_str_styled(3, 2, "> /", theme_other);
    themed.put_str_styled(4, 2, "────────────────────────────────────", theme_base);
    // Even if /clear has a different background, `>` on /compact strictly wins
    themed.put_str_styled(5, 2, "> /compact   Compact conversation history", theme_base);
    themed.put_str_styled(6, 2, "  /clear     Clear the terminal          ", theme_other);
    match engine.evaluate_focused_menu(&themed, 100) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 5);
            assert_eq!(command, "/compact");
        }
        other => panic!("expected indicator-selected /compact under themed colors, got: {other:?}"),
    }
}

#[test]
fn focused_menu_selection_handles_skills_prose_unfocused_panes_and_agent_mode() {
    let temp = TempDir::new("menu_sel_boundaries");
    write_sample_dictionaries(&temp.path);
    let codex_toml = r#"
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex/blob/main/codex-rs/tui/src/slash_command.rs"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/model"
en_desc_prefix = "choose what model and reasoning effort to use"
zh = "切换 Codex 模型"

[[entries]]
en = "/compact"
en_desc_prefix = "summarize conversation to prevent"
zh = "压缩 Codex 上下文"
"#;
    fs::write(temp.path.join("codex.toml"), codex_toml).unwrap();
    let mut engine = HoverEngine::load_from_dir(&temp.path);

    let bg_hi = hover_cn::CellStyle::default().with_bg(hover_cn::CellColor::Indexed(238));
    let fg_cyan = hover_cn::CellStyle::default().with_fg(hover_cn::CellColor::Indexed(6));

    // 1. Selected Skill (`/grill-me`, `/loop-me`) via indicator returns Unmapped and NEVER falls back
    let mut skill_indicator = ScreenFrame::new(110, 20);
    skill_indicator.add_focused_zone(Rect::new(20, 0, 90, 19), MatchZone::agent("agy"));
    skill_indicator.put_str(4, 24, "  /compact  historical chat mention");
    skill_indicator.put_str(8, 24, "│ > /                                                           │");
    skill_indicator.put_str(9, 24, "├───────────────────────────────────────────────────────────────┤");
    skill_indicator.put_str(
        10,
        24,
        "│   /compact        Compact conversation history and free space │",
    );
    skill_indicator.put_str(
        11,
        24,
        "│ > /grill-me       Stress-test a plan interactively            │",
    );
    assert_eq!(
        engine.evaluate_focused_menu(&skill_indicator, 110),
        hover_cn::MenuSelection::Unmapped {
            row: 11,
            command: "/grill-me".to_string(),
        }
    );

    // 2. Selected custom prompt with colon (`/prompts:deploy`) in codex via `›` returns Unmapped
    let mut skill_codex = ScreenFrame::new(110, 20);
    skill_codex.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("codex"));
    skill_codex.put_str(
        10,
        2,
        "  /model             choose what model and reasoning effort to use",
    );
    skill_codex.put_str(
        11,
        2,
        "› /prompts:deploy    Custom user deployment prompt",
    );
    skill_codex.put_str(
        12,
        2,
        "  /compact           summarize conversation to prevent hitting limit",
    );
    skill_codex.put_str(14, 2, "› /");
    assert_eq!(
        engine.evaluate_focused_menu(&skill_codex, 110),
        hover_cn::MenuSelection::Unmapped {
            row: 11,
            command: "/prompts:deploy".to_string(),
        }
    );

    // 3. Input prompt `> /com` directly above menu (0 gap lines, even with shaded bg) pairs cleanly
    let mut with_prompt = ScreenFrame::new(110, 20);
    with_prompt.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("agy"));
    with_prompt.put_str_styled(9, 2, "> /com                                    ", bg_hi);
    with_prompt.put_str_styled(10, 2, "> /compact   Compact conversation history", bg_hi);
    with_prompt.put_str(11, 2, "  /loop-me   Custom loop skill");
    match engine.evaluate_focused_menu(&with_prompt, 110) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 10);
            assert_eq!(command, "/compact");
        }
        other => panic!("expected Matched(/compact) directly below prompt, got: {other:?}"),
    }

    // 4. Empty prompt, ordinary text prompt, closed command with args, and chat prose MUST NOT trigger
    for (label, agent, lines) in [
        (
            "agy empty prompt below old menu",
            "agy",
            vec![
                (4u16, "> /compact   Compact conversation history"),
                (5, "  /loop-me   Custom loop skill"),
                (10, "> "),
            ],
        ),
        (
            "agy ordinary text prompt",
            "agy",
            vec![
                (4, "> /"),
                (5, "> /compact   Compact conversation history"),
                (10, "> explain /compact please"),
            ],
        ),
        (
            "agy closed command with args",
            "agy",
            vec![(10, "> /compact focus on tests"), (11, "  esc to cancel")],
        ),
        (
            "agy unpaired bottom output must not leak into historical prompt+menu above",
            "agy",
            vec![
                (2, "> /"),
                (3, "> /compact   Compact conversation history"),
                (4, "  /loop-me   Custom loop skill"),
                (10, "  /compact   output echo line without prompt"),
            ],
        ),
        (
            "codex closed command with args above history",
            "codex",
            vec![
                (8, "› /model       choose what model"),
                (9, "  /compact     summarize conversation"),
                (11, "› /compact now"),
            ],
        ),
        (
            "claude empty prompt",
            "claude",
            vec![
                (4, "❯ /compact   Clear conversation history"),
                (10, "❯\u{00a0}"),
            ],
        ),
        (
            "chat prose & code output without prompt",
            "agy",
            vec![
                (2, "Try /compact to save context space"),
                (3, "const p = \"/compact/sub\"; // /compact.rs"),
                (4, "> Run /compact when conversation gets long"),
            ],
        ),
    ] {
        let mut frame = ScreenFrame::new(110, 20);
        frame.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent(agent));
        for (row, text) in lines {
            frame.put_str_styled(row, 2, text, fg_cyan);
        }
        assert_eq!(
            engine.evaluate_focused_menu(&frame, 110),
            hover_cn::MenuSelection::None,
            "case `{label}` must NOT trigger MenuSelection"
        );
    }

    // 5. Unfocused agent pane with open menu must NOT trigger when another pane (or none) is focused
    let mut multi_pane = ScreenFrame::new(120, 20);
    multi_pane.add_zone(Rect::new(0, 0, 60, 19), MatchZone::agent("agy"));
    multi_pane.add_focused_zone(Rect::new(60, 0, 60, 19), MatchZone::agent("claude"));
    multi_pane.put_str(7, 2, "> /");
    multi_pane.put_str(8, 2, "> /compact   Compact conversation history");
    assert_eq!(
        engine.evaluate_focused_menu(&multi_pane, 120),
        hover_cn::MenuSelection::None
    );

    let mut no_focus = ScreenFrame::new(100, 20);
    no_focus.add_zone(Rect::new(0, 0, 100, 19), MatchZone::agent("agy"));
    no_focus.put_str(7, 2, "> /");
    no_focus.put_str(8, 2, "> /compact   Compact conversation history");
    assert_eq!(
        engine.evaluate_focused_menu(&no_focus, 100),
        hover_cn::MenuSelection::None
    );

    // 6. Host modal overlay covering menu rows prevents stale trigger
    let mut occluded = ScreenFrame::new(100, 20);
    occluded.add_focused_zone(Rect::new(0, 0, 100, 19), MatchZone::agent("agy"));
    occluded.add_zone(Rect::new(0, 6, 100, 6), MatchZone::host());
    occluded.put_str(7, 2, "> /");
    occluded.put_str(8, 2, "> /compact   Compact conversation history");
    assert_eq!(
        engine.evaluate_focused_menu(&occluded, 100),
        hover_cn::MenuSelection::None
    );

    // 7. HoverMode with agent_enabled = false completely disables Menu Selection Fallback
    let mut active_menu = ScreenFrame::new(100, 20);
    active_menu.add_focused_zone(Rect::new(0, 0, 100, 19), MatchZone::agent("agy"));
    active_menu.put_str(7, 2, "> /");
    active_menu.put_str(8, 2, "> /compact   Compact conversation history");

    engine.set_mode(hover_cn::HoverMode::host_only()).unwrap();
    assert_eq!(
        engine.evaluate_focused_menu(&active_menu, 100),
        hover_cn::MenuSelection::None
    );

    engine
        .set_mode(hover_cn::HoverMode::all_disabled())
        .unwrap();
    assert_eq!(
        engine.evaluate_focused_menu(&active_menu, 100),
        hover_cn::MenuSelection::None
    );

    engine.set_mode(hover_cn::HoverMode::agent_only()).unwrap();
    assert!(matches!(
        engine.evaluate_focused_menu(&active_menu, 100),
        hover_cn::MenuSelection::Matched { ref command, .. } if command == "/compact"
    ));

    // Empty dictionary dir returns None
    let empty_engine = HoverEngine::load_from_dir(&temp.path.join("missing"));
    assert_eq!(
        empty_engine.evaluate_focused_menu(&active_menu, 100),
        hover_cn::MenuSelection::None
    );
}

#[test]
fn priority_state_machine_follows_latest_change_between_mouse_hover_and_menu_selection() {
    let temp = TempDir::new("priority_state_machine");
    let host_toml = r#"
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
"#;
    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-26"

[[entries]]
en = "/compact"
en_desc_prefix = "Compact conversation history"
zh = "压缩对话上下文"

[[entries]]
en = "/help"
en_desc_prefix = "Show available commands"
zh = "查看帮助列表"
"#;
    fs::write(temp.path.join("host.toml"), host_toml).unwrap();
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();

    let mut engine = HoverEngine::load_from_dir(&temp.path);
    let mut priority = hover_cn::HoverPriorityState::new();

    let make_frame = |selected_idx: Option<usize>| -> ScreenFrame {
        let mut frame = ScreenFrame::new(100, 14);
        frame.add_focused_zone(Rect::new(20, 0, 80, 13), MatchZone::agent("agy"));
        // Host sidebar word "Blocked" at row 1, cols 2..9
        frame.put_str(1, 2, "Blocked");
        // Blank row at row 3 inside agent pane
        frame.put_str(3, 22, "plain output line");

        let rows = [
            "/compact     Compact conversation history",
            "/help        Show available commands",
            "/my-skill    Custom local workflow",
        ];
        if let Some(sel) = selected_idx {
            frame.put_str(5, 22, "> /");
            for (idx, text) in rows.iter().enumerate() {
                let prefix = if idx == sel { "> " } else { "  " };
                frame.put_str(6 + idx as u16, 22, &format!("{prefix}{text}"));
            }
        } else {
            frame.put_str(5, 22, "> ");
        }
        frame
    };

    // 1. Default open slash menu with no mouse movement -> menu priority shows /compact, no underline
    let frame_sel_compact = make_frame(Some(0));
    let out1 = priority.evaluate(&engine, &frame_sel_compact, None, 100);
    assert_eq!(out1.matched_key.as_deref(), Some("/compact"));
    assert_eq!(out1.underline_span, None);
    assert!(out1.bar_text.contains("[/compact] ｜ 压缩对话上下文"));

    // 2. Move mouse onto host word "Blocked" -> mouse priority with Hover Underline on "Blocked"
    let out2 = priority.evaluate(&engine, &frame_sel_compact, Some((4, 1)), 100);
    assert_eq!(out2.matched_key.as_deref(), Some("Blocked"));
    assert_eq!(
        out2.underline_span,
        Some(hover_cn::HitSpan {
            row: 1,
            start_col: 2,
            end_col: 9,
        })
    );

    // 3. Move mouse onto another slash command (/help description on row 7) -> mouse priority + underline on /help
    let out3 = priority.evaluate(&engine, &frame_sel_compact, Some((40, 7)), 100);
    assert_eq!(out3.matched_key.as_deref(), Some("/help"));
    assert_eq!(
        out3.underline_span,
        Some(hover_cn::HitSpan {
            row: 7,
            start_col: 24,
            end_col: 29,
        })
    );

    // 4a. Move mouse onto blank space (no dictionary hit) -> falls back to selected menu /compact, no underline
    let out4a = priority.evaluate(&engine, &frame_sel_compact, Some((25, 3)), 100);
    assert_eq!(out4a.matched_key.as_deref(), Some("/compact"));
    assert_eq!(out4a.underline_span, None);

    // 4b. Move mouse onto Skill row (/my-skill, no dictionary hit) -> falls back to selected menu /compact, no underline
    let out4b = priority.evaluate(&engine, &frame_sel_compact, Some((26, 8)), 100);
    assert_eq!(out4b.matched_key.as_deref(), Some("/compact"));
    assert_eq!(out4b.underline_span, None);

    // 5. Move mouse back onto "Blocked" -> shows Blocked with underline
    let out5 = priority.evaluate(&engine, &frame_sel_compact, Some((4, 1)), 100);
    assert_eq!(out5.matched_key.as_deref(), Some("Blocked"));
    assert!(out5.underline_span.is_some());

    // 6. Preview menu change to /help while mouse stays at (4, 1) -> preview returns /help without mutating state
    let frame_sel_help = make_frame(Some(1));
    let preview_help = priority.preview(&engine, &frame_sel_help, Some((4, 1)), 100);
    assert_eq!(preview_help.matched_key.as_deref(), Some("/help"));
    assert_eq!(preview_help.underline_span, None);
    // State was not mutated by preview: re-evaluating original frame still shows Blocked
    assert_eq!(
        priority
            .evaluate(&engine, &frame_sel_compact, Some((4, 1)), 100)
            .matched_key
            .as_deref(),
        Some("Blocked")
    );

    // Now actually evaluate menu change to /help with stationary mouse -> switches to menu priority, clears underline
    let out6 = priority.evaluate(&engine, &frame_sel_help, Some((4, 1)), 100);
    assert_eq!(out6.matched_key.as_deref(), Some("/help"));
    assert_eq!(out6.underline_span, None);

    // 7. Change menu selection to Skill (/my-skill) while mouse stays stationary on "Blocked"
    //    -> switches/stays menu priority, clears bar to idle and removes underline (no fallback to stationary mouse)
    let frame_sel_skill = make_frame(Some(2));
    let out7 = priority.evaluate(&engine, &frame_sel_skill, Some((4, 1)), 100);
    assert_eq!(out7.matched_key, None);
    assert_eq!(out7.underline_span, None);
    assert_eq!(out7.bar_text, "悬停译文：宿主+代理");

    // 8. Move mouse slightly (still on "Blocked", col 5 instead of 4) -> restores mouse hover with underline
    let out8 = priority.evaluate(&engine, &frame_sel_skill, Some((5, 1)), 100);
    assert_eq!(out8.matched_key.as_deref(), Some("Blocked"));
    assert_eq!(
        out8.underline_span,
        Some(hover_cn::HitSpan {
            row: 1,
            start_col: 2,
            end_col: 9,
        })
    );

    // 9. Toggling HoverMode to host_only while hovering "Blocked" with menu open keeps host hover active
    engine.set_mode(hover_cn::HoverMode::host_only()).unwrap();
    let out9 = priority.evaluate(&engine, &frame_sel_help, Some((5, 1)), 100);
    assert_eq!(out9.matched_key.as_deref(), Some("Blocked"));
    assert!(out9.underline_span.is_some());

    // Restore all_enabled, hover "Blocked", then close menu completely -> returns to idle until mouse moves again
    engine.set_mode(hover_cn::HoverMode::all_enabled()).unwrap();
    let _ = priority.evaluate(&engine, &frame_sel_compact, Some((4, 1)), 100);
    let _ = priority.evaluate(&engine, &frame_sel_compact, Some((5, 1)), 100);
    let frame_no_menu = make_frame(None);
    let out10 = priority.evaluate(&engine, &frame_no_menu, Some((5, 1)), 100);
    assert_eq!(out10.matched_key, None);
    assert_eq!(out10.underline_span, None);
    assert_eq!(out10.bar_text, "悬停译文：宿主+代理");

    // 10. Neither mouse nor menu hits any dictionary entry -> idle bar and no underline
    let out11 = priority.evaluate(&engine, &frame_no_menu, Some((25, 3)), 100);
    assert_eq!(out11.matched_key, None);
    assert_eq!(out11.underline_span, None);
    assert_eq!(out11.bar_text, "悬停译文：宿主+代理");
}

#[test]
fn menu_selection_and_full_row_hotzone_work_regardless_of_tui_description_wording() {
    let engine = load_committed_dicts("agy.toml");

    // Real agy TUI menu descriptions differ from web docs wording (e.g. /clear, /codesearch, /compact)
    let mut frame = ScreenFrame::new(110, 16);
    frame.add_focused_zone(Rect::new(0, 0, 110, 15), MatchZone::agent("agy"));
    frame.put_str(3, 2, "> /c");
    frame.put_str(4, 2, "────────────────────────────────────────────────────────");
    frame.put_str(
        5,
        2,
        "  /clear        Clear conversation and start a new one",
    );
    frame.put_str(
        6,
        2,
        "> /codesearch   Search code in the workspace (usage: /codesearch <query>)",
    );
    frame.put_str(
        7,
        2,
        "  /compact      Completely reworded future description text",
    );
    frame.put_str(
        8,
        2,
        "  /my-skill     Custom user skill not in dictionary",
    );

    // 1. Keyboard Menu Selection Fallback hits /codesearch despite different TUI description wording
    match engine.evaluate_focused_menu(&frame, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 6);
            assert_eq!(command, "/codesearch");
            assert!(output.bar_text.starts_with("[/codesearch] ｜ "));
            assert_eq!(output.underline_span, None);
        }
        other => panic!("expected Matched(/codesearch), got: {other:?}"),
    }

    // 2. Mouse hovering over the description column of /compact still activates full-row hotzone
    //    and underlines only `/compact`
    let hover_desc = engine.evaluate_frame(&frame, 35, 7, 110);
    assert_eq!(hover_desc.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        hover_desc.underline_span,
        Some(hover_cn::HitSpan {
            row: 7,
            start_col: 4,
            end_col: 12,
        })
    );

    // 3. Selecting a Skill row still returns Unmapped (never falls back to adjacent built-in)
    let mut skill_frame = ScreenFrame::new(110, 16);
    skill_frame.add_focused_zone(Rect::new(0, 0, 110, 15), MatchZone::agent("agy"));
    skill_frame.put_str(3, 2, "> /");
    skill_frame.put_str(4, 2, "────────────────────────────────────────────────────────");
    skill_frame.put_str(5, 2, "  /clear        Clear conversation and start a new one");
    skill_frame.put_str(6, 2, "> /my-skill     Custom user skill not in dictionary");
    assert_eq!(
        engine.evaluate_focused_menu(&skill_frame, 110),
        hover_cn::MenuSelection::Unmapped {
            row: 6,
            command: "/my-skill".to_string(),
        }
    );

    // 4. Chat transcript bullets (`• /thinking ...`, `- /thinking ...`) and wrapped inline-code lines
    //    must NOT trigger when no menu is open
    let fg_cyan = hover_cn::CellStyle::default().with_fg(hover_cn::CellColor::Indexed(6));
    let mut chat_only = ScreenFrame::new(110, 16);
    chat_only.add_focused_zone(Rect::new(0, 0, 110, 15), MatchZone::agent("agy"));
    chat_only.put_str_styled(2, 2, "• /thinking   controls live thinking display", fg_cyan);
    chat_only.put_str_styled(4, 2, "- /thinking   persists showThinking setting", fg_cyan);
    chat_only.put_str_styled(6, 2, "  /thinking [on|off] streams full thinking", fg_cyan);
    assert_eq!(
        engine.evaluate_focused_menu(&chat_only, 110),
        hover_cn::MenuSelection::None
    );

    // 5. All-Skill visible menu page below a chat transcript mentioning `/thinking` MUST return Unmapped
    //    and NEVER fall through upward into chat history above!
    let mut all_skill_menu = ScreenFrame::new(110, 16);
    all_skill_menu.add_focused_zone(Rect::new(0, 0, 110, 15), MatchZone::agent("agy"));
    all_skill_menu.put_str_styled(2, 2, "  /thinking   previously discussed command", fg_cyan);
    all_skill_menu.put_str(8, 2, "> /skill");
    all_skill_menu.put_str(9, 2, "────────────────────────────────────────────────────────");
    all_skill_menu.put_str(10, 2, "  /skill-alpha   First custom user skill");
    all_skill_menu.put_str(11, 2, "> /skill-beta    Second custom user skill");
    all_skill_menu.put_str(12, 2, "  /skill-gamma   Third custom user skill");
    assert_eq!(
        engine.evaluate_focused_menu(&all_skill_menu, 110),
        hover_cn::MenuSelection::Unmapped {
            row: 11,
            command: "/skill-beta".to_string(),
        }
    );
}

#[test]
fn prompt_anchored_baselines_match_real_agy_claude_and_codex_slash_layouts() {
    let engine = load_committed_dicts("agy.toml");

    // 1. agy: typing `/` (menu below input line surrounded by horizontal dividers, footer lines skipped)
    let mut agy_slash = ScreenFrame::new(110, 20);
    agy_slash.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("agy"));
    agy_slash.put_str(4, 2, "Previous chat: try /help later");
    agy_slash.put_str(7, 0, "────────────────────────────────────────────────────────────────────────");
    agy_slash.put_str(8, 0, "> /");
    agy_slash.put_str(9, 0, "────────────────────────────────────────────────────────────────────────");
    agy_slash.put_str(10, 0, "> /exit      Exit the CLI");
    agy_slash.put_str(11, 0, "  /clear     Clear conversation history");
    agy_slash.put_str(12, 0, "  /help      Show available commands");
    agy_slash.put_str(13, 0, "  ↓ 81 more");
    agy_slash.put_str(14, 0, "");
    agy_slash.put_str(15, 0, "  ↑/↓ Navigate · enter Select · tab Complete");
    agy_slash.put_str(16, 0, "  esc to cancel");
    match engine.evaluate_focused_menu(&agy_slash, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 10);
            assert_eq!(command, "/exit");
            assert_eq!(output.underline_span, None);
            assert!(output.bar_text.starts_with("[/exit] ｜ "));
        }
        other => panic!("agy `/` baseline failed: {other:?}"),
    }

    // 2. agy: typing `/m` with scrolled menu (`↑ 2 more` between divider and menu rows)
    let mut agy_m = ScreenFrame::new(110, 20);
    agy_m.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("agy"));
    agy_m.put_str(7, 0, "────────────────────────────────────────────────────────────────────────");
    agy_m.put_str(8, 0, "> /m");
    agy_m.put_str(9, 0, "────────────────────────────────────────────────────────────────────────");
    agy_m.put_str(10, 0, "  ↑ 2 more");
    agy_m.put_str(11, 0, "  /mcp       Manage MCP servers");
    agy_m.put_str(12, 0, "> /model     Select or switch the active model");
    agy_m.put_str(13, 0, "  ↓ 4 more");
    agy_m.put_str(14, 0, "  ↑/↓ Navigate · enter Select · tab Complete");
    match engine.evaluate_focused_menu(&agy_m, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 12);
            assert_eq!(command, "/model");
            assert!(output.bar_text.starts_with("[/model] ｜ "));
        }
        other => panic!("agy `/m` scrolled baseline failed: {other:?}"),
    }

    // 3. claude: typing `/` with non-breaking space `\u{00a0}` after `❯`, menu below divider
    let mut claude_slash = ScreenFrame::new(110, 20);
    claude_slash.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("claude"));
    claude_slash.put_str(7, 0, "────────────────────────────────────────────────────────────────────────");
    claude_slash.put_str(8, 0, "❯\u{00a0}/");
    claude_slash.put_str(9, 0, "────────────────────────────────────────────────────────────────────────");
    claude_slash.put_str(10, 0, "  ❯ /clear     Clear conversation history and free up context");
    claude_slash.put_str(11, 0, "    /compact   Clear conversation history but keep a summary");
    claude_slash.put_str(12, 0, "  ↓ 40 more");
    claude_slash.put_str(14, 0, "  esc to cancel");
    match engine.evaluate_focused_menu(&claude_slash, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 10);
            assert_eq!(command, "/clear");
            assert!(output.bar_text.starts_with("[/clear] ｜ "));
        }
        other => panic!("claude `/` baseline failed: {other:?}"),
    }

    // 4. claude: typing `/m` with non-breaking space `\u{00a0}` and second item selected
    let mut claude_m = ScreenFrame::new(110, 20);
    claude_m.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("claude"));
    claude_m.put_str(7, 0, "────────────────────────────────────────────────────────────────────────");
    claude_m.put_str(8, 0, "❯\u{00a0}/m");
    claude_m.put_str(9, 0, "────────────────────────────────────────────────────────────────────────");
    claude_m.put_str(10, 0, "    /mcp       Manage MCP servers");
    claude_m.put_str(11, 0, "  ❯\u{00a0}/model     Select or change the AI model");
    claude_m.put_str(12, 0, "  esc to cancel");
    match engine.evaluate_focused_menu(&claude_m, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 11);
            assert_eq!(command, "/model");
            assert!(output.bar_text.starts_with("[/model] ｜ "));
        }
        other => panic!("claude `/m` baseline failed: {other:?}"),
    }

    // 5. codex: typing `/` (menu rendered ABOVE prompt across blank line, `›` indicator)
    let mut codex_slash = ScreenFrame::new(110, 20);
    codex_slash.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("codex"));
    codex_slash.put_str(9, 0, "› /model       choose what model and reasoning effort to use");
    codex_slash.put_str(10, 0, "  /compact     summarize conversation to prevent hitting limit");
    codex_slash.put_str(11, 0, "  /permissions choose what Codex is allowed to do");
    codex_slash.put_str(12, 0, "");
    codex_slash.put_str(13, 0, "› /");
    codex_slash.put_str(15, 0, "  gpt-5.4 high · 100% left · ~/workspace/herdr-cn");
    match engine.evaluate_focused_menu(&codex_slash, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 9);
            assert_eq!(command, "/model");
            assert!(output.bar_text.starts_with("[/model] ｜ "));
        }
        other => panic!("codex `/` baseline failed: {other:?}"),
    }

    // 6. codex: typing `/m` with scroll hint `↓ 3 more` between menu and prompt
    let mut codex_m = ScreenFrame::new(110, 20);
    codex_m.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("codex"));
    codex_m.put_str(9, 0, "  /mcp         list configured MCP tools");
    codex_m.put_str(10, 0, "› /model       choose what model and reasoning effort to use");
    codex_m.put_str(11, 0, "  ↓ 3 more");
    codex_m.put_str(12, 0, "");
    codex_m.put_str(13, 0, "› /m");
    codex_m.put_str(15, 0, "  gpt-5.4 high · 100% left · ~/workspace/herdr-cn");
    match engine.evaluate_focused_menu(&codex_m, 110) {
        hover_cn::MenuSelection::Matched {
            row,
            command,
            output,
        } => {
            assert_eq!(row, 10);
            assert_eq!(command, "/model");
            assert!(output.bar_text.starts_with("[/model] ｜ "));
        }
        other => panic!("codex `/m` scrolled baseline failed: {other:?}"),
    }

    // 7. Wrong indicator or direction for known agent must NOT match
    let mut agy_wrong_indicator = ScreenFrame::new(110, 20);
    agy_wrong_indicator.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("agy"));
    agy_wrong_indicator.put_str(8, 0, "> /m");
    agy_wrong_indicator.put_str(9, 0, "────────────────────────────────────────");
    agy_wrong_indicator.put_str(10, 0, "❯ /model     Select or switch the active model");
    agy_wrong_indicator.put_str(11, 0, "  /mcp       Manage MCP servers");
    assert_eq!(
        engine.evaluate_focused_menu(&agy_wrong_indicator, 110),
        hover_cn::MenuSelection::None
    );

    let mut codex_wrong_direction = ScreenFrame::new(110, 20);
    codex_wrong_direction.add_focused_zone(Rect::new(0, 0, 110, 19), MatchZone::agent("codex"));
    codex_wrong_direction.put_str(8, 0, "› /m");
    codex_wrong_direction.put_str(10, 0, "› /model     choose what model and reasoning effort to use");
    codex_wrong_direction.put_str(11, 0, "  /compact   summarize conversation");
    assert_eq!(
        engine.evaluate_focused_menu(&codex_wrong_direction, 110),
        hover_cn::MenuSelection::None
    );
}

#[test]
fn prompt_anchored_narrow_screen_single_row_and_unknown_agent_fallback() {
    let temp = TempDir::new("narrow_single_unknown");
    let agy_toml = r#"
[meta]
kind = "agent"
target = "agy"
en_doc_url = "https://antigravity.google/docs/cli/reference.md"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/add-dir"
zh = "向工作区添加目录"

[[entries]]
en = "/mcp"
zh = "管理 MCP 服务"

[[entries]]
en = "/model"
zh = "切换默认模型"
"#;
    let codex_toml = r#"
[meta]
kind = "agent"
target = "codex"
en_doc_url = "https://github.com/openai/codex"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/clear"
zh = "清空当前对话"

[[entries]]
en = "/compact"
zh = "压缩上下文"

[[entries]]
en = "/model"
zh = "切换模型"
"#;
    let opencode_toml = r#"
[meta]
kind = "agent"
target = "opencode"
en_doc_url = "https://opencode.ai/docs"
zh_doc_url = "none"
verified_at = "2026-11-27"

[[entries]]
en = "/models"
zh = "切换 OpenCode 模型"

[[entries]]
en = "/compact"
zh = "压缩 OpenCode 会话"
"#;
    fs::write(temp.path.join("agy.toml"), agy_toml).unwrap();
    fs::write(temp.path.join("codex.toml"), codex_toml).unwrap();
    fs::write(temp.path.join("opencode.toml"), opencode_toml).unwrap();
    let engine = HoverEngine::load_from_dir(&temp.path);

    // 1. Narrow split pane: multi-row menu (>= 2 rows) with NO descriptions still matches (even with 0 gap lines)
    let mut narrow_agy = ScreenFrame::new(24, 14);
    narrow_agy.add_focused_zone(Rect::new(0, 0, 24, 13), MatchZone::agent("agy"));
    narrow_agy.put_str(5, 0, "> /m");
    narrow_agy.put_str(6, 0, "  /mcp");
    narrow_agy.put_str(7, 0, "> /model");
    match engine.evaluate_focused_menu(&narrow_agy, 80) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 7);
            assert_eq!(command, "/model");
        }
        other => panic!("narrow multi-row agy menu failed: {other:?}"),
    }

    // 2. Single-row filtered menu WITH non-empty description matches
    let mut single_with_desc = ScreenFrame::new(90, 14);
    single_with_desc.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("agy"));
    single_with_desc.put_str(5, 0, "> /add-dir");
    single_with_desc.put_str(6, 0, "────────────────────────────────────────");
    single_with_desc.put_str(7, 0, "> /add-dir   Add a directory to the workspace");
    match engine.evaluate_focused_menu(&single_with_desc, 90) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 7);
            assert_eq!(command, "/add-dir");
        }
        other => panic!("single-row filtered menu with description failed: {other:?}"),
    }

    // 3. Codex closed menu: bare historical `› /clear` right above `› /compact` MUST NOT trigger as single-row menu
    let mut codex_bare_history = ScreenFrame::new(90, 14);
    codex_bare_history.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("codex"));
    codex_bare_history.put_str(8, 0, "› /clear");
    codex_bare_history.put_str(9, 0, "");
    codex_bare_history.put_str(10, 0, "› /compact");
    assert_eq!(
        engine.evaluate_focused_menu(&codex_bare_history, 90),
        hover_cn::MenuSelection::None
    );

    // 4. Gap > 3 lines between Prompt Anchor and menu block must NOT match
    let mut too_much_gap = ScreenFrame::new(90, 16);
    too_much_gap.add_focused_zone(Rect::new(0, 0, 90, 15), MatchZone::agent("agy"));
    too_much_gap.put_str(3, 0, "> /m");
    // 4 blank gap lines (rows 4, 5, 6, 7)
    too_much_gap.put_str(8, 0, "> /model     Select or switch model");
    too_much_gap.put_str(9, 0, "  /mcp       Manage MCP servers");
    assert_eq!(
        engine.evaluate_focused_menu(&too_much_gap, 90),
        hover_cn::MenuSelection::None
    );

    // 5. Unknown agent (`opencode`) conservative fallback:
    //    5a. Below layout with `❯` indicator
    let mut unknown_below = ScreenFrame::new(90, 14);
    unknown_below.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("opencode"));
    unknown_below.put_str(5, 0, "❯ /m");
    unknown_below.put_str(6, 0, "────────────────────────────────────────");
    unknown_below.put_str(7, 0, "❯ /models    Switch active model");
    unknown_below.put_str(8, 0, "  /compact   Compact session");
    match engine.evaluate_focused_menu(&unknown_below, 90) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 7);
            assert_eq!(command, "/models");
        }
        other => panic!("unknown agent below fallback failed: {other:?}"),
    }

    //    5b. Above layout with `›` indicator
    let mut unknown_above = ScreenFrame::new(90, 14);
    unknown_above.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("opencode"));
    unknown_above.put_str(6, 0, "  /models    Switch active model");
    unknown_above.put_str(7, 0, "› /compact   Compact session");
    unknown_above.put_str(9, 0, "› /");
    match engine.evaluate_focused_menu(&unknown_above, 90) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 7);
            assert_eq!(command, "/compact");
        }
        other => panic!("unknown agent above fallback failed: {other:?}"),
    }

    //    5c. Unknown agent still forbids color-only guessing and promptless menus
    let bg_hi = hover_cn::CellStyle::default().with_bg(hover_cn::CellColor::Indexed(238));
    let mut unknown_styled_no_ind = ScreenFrame::new(90, 14);
    unknown_styled_no_ind.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("opencode"));
    unknown_styled_no_ind.put_str(5, 0, "> /");
    unknown_styled_no_ind.put_str_styled(6, 0, "  /models    Switch active model", bg_hi);
    unknown_styled_no_ind.put_str(7, 0, "  /compact   Compact session");
    assert_eq!(
        engine.evaluate_focused_menu(&unknown_styled_no_ind, 90),
        hover_cn::MenuSelection::None
    );

    let mut unknown_no_prompt = ScreenFrame::new(90, 14);
    unknown_no_prompt.add_focused_zone(Rect::new(0, 0, 90, 13), MatchZone::agent("opencode"));
    unknown_no_prompt.put_str(6, 0, "> /models    Switch active model");
    unknown_no_prompt.put_str(7, 0, "  /compact   Compact session");
    assert_eq!(
        engine.evaluate_focused_menu(&unknown_no_prompt, 90),
        hover_cn::MenuSelection::None
    );
}

#[test]
fn agent_pane_mouse_hover_unifies_to_active_prompt_and_open_menu_only() {
    let engine = load_committed_dicts("agy.toml");

    // 1. agy pane with chat history, historical command echo, code output, path text,
    //    active Prompt Anchor (`> /compact`), and open completion menu below (built-in + Skill).
    let mut agy_frame = ScreenFrame::new(110, 18);
    agy_frame.add_focused_zone(Rect::new(20, 0, 90, 17), MatchZone::agent("agy"));
    // Host sidebar word
    agy_frame.put_str(1, 2, "Blocked");
    // Chat transcript / AI response / historical echo / code output / path text inside agy pane
    agy_frame.put_str(2, 22, "Assistant: run /compact or /clear to reset context");
    agy_frame.put_str(3, 22, "> /help");
    agy_frame.put_str(4, 22, "    let cmd = \"/model\"; // see src/compact/mod.rs");
    agy_frame.put_str(5, 22, "  /compact   quoted menu line in transcript");
    // Active Prompt Anchor and open completion menu below
    agy_frame.put_str(8, 22, "> /compact");
    agy_frame.put_str(9, 22, "────────────────────────────────────────────────────────");
    agy_frame.put_str(10, 22, "> /compact    Summarize the conversation into a checkpoint");
    agy_frame.put_str(11, 22, "  /clear      Clear conversation and start a new one");
    agy_frame.put_str(12, 22, "  /my-skill   Custom user skill not in dictionary");

    // 1a. Chat transcript, historical echo, code output, and quoted menu line MUST NOT trigger
    for row in [2u16, 3, 4, 5] {
        for col in 20..110 {
            let out = engine.evaluate_frame(&agy_frame, col, row, 110);
            assert_eq!(
                out.matched_key, None,
                "chat/transcript row {row} col {col} must not trigger hover: {out:?}"
            );
            assert_eq!(out.underline_span, None);
        }
    }

    // 1b. Active Prompt Anchor (`> /compact` at row 8, cols 24..32):
    //     Only `/compact` hits and is underlined; indicator `>` (col 22), space (23), trailing space (32+) miss.
    assert_eq!(engine.evaluate_frame(&agy_frame, 22, 8, 110).matched_key, None);
    assert_eq!(engine.evaluate_frame(&agy_frame, 23, 8, 110).matched_key, None);
    for col in 24..32 {
        let hit = engine.evaluate_frame(&agy_frame, col, 8, 110);
        assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
        assert_eq!(
            hit.underline_span,
            Some(hover_cn::HitSpan {
                row: 8,
                start_col: 24,
                end_col: 32,
            })
        );
        assert_eq!(hit.hit_span, hit.underline_span);
    }
    assert_eq!(engine.evaluate_frame(&agy_frame, 32, 8, 110).matched_key, None);

    // 1c. Open menu built-in rows (both selected row 10 and unselected row 11):
    //     Continuous full-row hotzone from indicator column (col 22) through end of description,
    //     while Hover Underline covers ONLY `/command`.
    for col in 22..80 {
        let hit = engine.evaluate_frame(&agy_frame, col, 10, 110);
        assert_eq!(
            hit.matched_key.as_deref(),
            Some("/compact"),
            "selected menu row hotzone broke at col {col}"
        );
        assert_eq!(
            hit.underline_span,
            Some(hover_cn::HitSpan {
                row: 10,
                start_col: 24,
                end_col: 32,
            })
        );
    }
    assert_eq!(engine.evaluate_frame(&agy_frame, 80, 10, 110).matched_key, None);

    // Unselected built-in row (`  /clear      Clear conversation and start a new one` at row 11):
    // indicator column (cols 22..24), command (24..30), gap, and description (through col 74) all hit `/clear`.
    for col in 22..74 {
        let hit = engine.evaluate_frame(&agy_frame, col, 11, 110);
        assert_eq!(
            hit.matched_key.as_deref(),
            Some("/clear"),
            "unselected menu row hotzone broke at col {col}"
        );
        assert_eq!(
            hit.underline_span,
            Some(hover_cn::HitSpan {
                row: 11,
                start_col: 24,
                end_col: 30,
            })
        );
    }
    assert_eq!(engine.evaluate_frame(&agy_frame, 74, 11, 110).matched_key, None);

    // 1d. Open menu Skill row (`  /my-skill   Custom...` at row 12):
    //     No dictionary hit and no Hover Underline; under HoverPriorityState falls back to selected /compact.
    for col in 22..75 {
        let out = engine.evaluate_frame(&agy_frame, col, 12, 110);
        assert_eq!(out.matched_key, None);
        assert_eq!(out.underline_span, None);
    }
    let mut priority = hover_cn::HoverPriorityState::new();
    let _ = priority.evaluate(&engine, &agy_frame, Some((4, 1)), 110);
    let fallback = priority.evaluate(&engine, &agy_frame, Some((26, 12)), 110);
    assert_eq!(fallback.matched_key.as_deref(), Some("/compact"));
    assert_eq!(fallback.underline_span, None);

    // 2. Closed menu with active Prompt Anchor having arguments (`> /model sonnet`):
    //    `/model` on prompt row still triggers hover + underline; arguments `sonnet` and blank space miss;
    //    Menu Selection Fallback stays None.
    let mut closed_prompt_frame = ScreenFrame::new(100, 12);
    closed_prompt_frame.add_focused_zone(Rect::new(0, 0, 100, 11), MatchZone::agent("agy"));
    closed_prompt_frame.put_str(3, 2, "You can run /model anytime");
    closed_prompt_frame.put_str(6, 2, "> /model sonnet");
    assert_eq!(
        engine.evaluate_focused_menu(&closed_prompt_frame, 100),
        hover_cn::MenuSelection::None
    );
    assert_eq!(
        engine.evaluate_frame(&closed_prompt_frame, 16, 3, 100).matched_key,
        None
    );
    for col in 4..10 {
        let hit = engine.evaluate_frame(&closed_prompt_frame, col, 6, 100);
        assert_eq!(hit.matched_key.as_deref(), Some("/model"));
        assert_eq!(
            hit.underline_span,
            Some(hover_cn::HitSpan {
                row: 6,
                start_col: 4,
                end_col: 10,
            })
        );
    }
    for col in [2u16, 3, 10, 11, 14, 20] {
        let out = engine.evaluate_frame(&closed_prompt_frame, col, 6, 100);
        assert_eq!(out.matched_key, None, "arg/whitespace col {col} must not hit");
        assert_eq!(out.underline_span, None);
    }

    // 3. Multi-pane split view: focused agy pane on left, unfocused visible codex pane on right.
    //    Hovering unfocused codex pane's open menu or active prompt triggers codex translation + underline,
    //    without affecting focused agy pane's Menu Selection Fallback.
    let mut split = ScreenFrame::new(140, 16);
    split.add_focused_zone(Rect::new(0, 0, 70, 15), MatchZone::agent("agy"));
    split.add_zone(Rect::new(70, 0, 70, 15), MatchZone::agent("codex"));

    // Focused agy pane (cols 0..70)
    split.put_str(4, 2, "> /c");
    split.put_str(5, 2, "────────────────────────────────────────");
    split.put_str(6, 2, "> /clear      Clear conversation");
    split.put_str(7, 2, "  /compact    Summarize conversation");

    // Unfocused codex pane (cols 70..140): above-prompt menu + active prompt + chat prose
    split.put_str(2, 72, "Transcript mentions /model in prose");
    split.put_str(6, 72, "› /model      choose what model to use");
    split.put_str(7, 72, "  /compact    summarize conversation");
    split.put_str(9, 72, "› /compact");

    // Focused menu fallback must strictly stay on focused agy pane's `/clear`
    match engine.evaluate_focused_menu(&split, 140) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 6);
            assert_eq!(command, "/clear");
        }
        other => panic!("expected focused agy /clear, got {other:?}"),
    }

    // Unfocused codex pane: prose at row 2 misses
    assert_eq!(engine.evaluate_frame(&split, 94, 2, 140).matched_key, None);

    // Unfocused codex pane: hovering open menu description on row 6 hits `/model` with underline on cols 74..80
    let codex_menu_hit = engine.evaluate_frame(&split, 95, 6, 140);
    assert_eq!(codex_menu_hit.matched_key.as_deref(), Some("/model"));
    assert_eq!(
        codex_menu_hit.underline_span,
        Some(hover_cn::HitSpan {
            row: 6,
            start_col: 74,
            end_col: 80,
        })
    );

    // Unfocused codex pane: hovering active prompt `/compact` on row 9 hits `/compact` with underline on cols 74..82
    let codex_prompt_hit = engine.evaluate_frame(&split, 76, 9, 140);
    assert_eq!(codex_prompt_hit.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        codex_prompt_hit.underline_span,
        Some(hover_cn::HitSpan {
            row: 9,
            start_col: 74,
            end_col: 82,
        })
    );

    // Focused menu fallback is still unaffected after hovering unfocused codex pane
    match engine.evaluate_focused_menu(&split, 140) {
        hover_cn::MenuSelection::Matched { row, command, .. } => {
            assert_eq!(row, 6);
            assert_eq!(command, "/clear");
        }
        other => panic!("expected focused agy /clear after unfocused hover, got {other:?}"),
    }
}

#[test]
fn unselected_menu_below_typed_prompt_with_offset_command_column_still_pairs() {
    let engine = load_committed_dicts("agy.toml");
    let mut frame = ScreenFrame::new(60, 4);
    frame.add_focused_zone(Rect::new(0, 0, 60, 4), MatchZone::agent("agy"));
    frame.put_str(0, 0, "  chat prose mentioning /compact in history");
    frame.put_str(1, 0, "  > /compact");
    frame.put_str(2, 0, "  /compact    Compact conversation history");
    frame.put_str(3, 0, "  /help       Show available commands");
    let hit = engine.evaluate_frame(&frame, 20, 2, 100);
    assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        hit.underline_span,
        Some(hover_cn::HitSpan { row: 2, start_col: 2, end_col: 10 })
    );
}

#[test]
fn prompt_anchor_hover_survives_menu_rows_cleared_by_patch() {
    let engine = load_committed_dicts("agy.toml");
    let mut frame = ScreenFrame::new(60, 4);
    frame.add_focused_zone(Rect::new(0, 0, 60, 4), MatchZone::agent("agy"));
    frame.put_str(0, 0, "  chat prose mentioning /compact in history");
    frame.put_str(1, 0, "  > /compact");
    // Menu row gone: only a stale single menu-looking row remains below the prompt.
    frame.put_str(2, 0, "  plain updated line without command  ");
    frame.put_str(3, 0, "  /help       Show available commands");
    let hit = engine.evaluate_frame(&frame, 6, 1, 100);
    assert_eq!(hit.matched_key.as_deref(), Some("/compact"));
    assert_eq!(
        hit.underline_span,
        Some(hover_cn::HitSpan { row: 1, start_col: 4, end_col: 12 })
    );
}
