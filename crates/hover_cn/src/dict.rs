use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentTarget(String);

impl AgentTarget {
    pub fn new(raw: impl AsRef<str>) -> Option<Self> {
        let normalized = raw.as_ref().trim().to_ascii_lowercase();
        if normalized.is_empty() {
            None
        } else {
            Some(Self(normalized))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverEntry {
    pub en: String,
    pub en_chars: Vec<char>,
    pub en_desc_prefix_chars: Vec<char>,
    pub zh: String,
    pub detail: String,
    pub usage: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictKind {
    Host,
    Agent,
}

#[derive(Debug, Clone)]
pub struct LoadedDictionaries {
    host_entries: Vec<HoverEntry>,
    agent_entries: HashMap<AgentTarget, Vec<HoverEntry>>,
}

impl LoadedDictionaries {
    pub fn is_empty(&self) -> bool {
        self.host_entries.is_empty() && self.agent_entries.values().all(Vec::is_empty)
    }

    pub fn host_entries(&self) -> &[HoverEntry] {
        &self.host_entries
    }

    pub fn agent_entries(&self, target: &AgentTarget) -> &[HoverEntry] {
        self.agent_entries
            .get(target)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

pub fn load_dictionaries_from_dir(dict_dir: &Path) -> LoadedDictionaries {
    let mut host_entries = Vec::new();
    let mut agent_entries: HashMap<AgentTarget, Vec<HoverEntry>> = HashMap::new();

    let Ok(read_dir) = fs::read_dir(dict_dir) else {
        return LoadedDictionaries {
            host_entries,
            agent_entries,
        };
    };

    let mut paths: Vec<_> = read_dir
        .filter_map(|res| res.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("toml"))
        .collect();
    paths.sort();

    for path in paths {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let Some((kind, target, entries)) = parse_dictionary_toml(&content) else {
            continue;
        };
        if entries.is_empty() {
            continue;
        }
        match kind {
            DictKind::Host => {
                host_entries.extend(entries);
            }
            DictKind::Agent => {
                if let Some(agent_target) = AgentTarget::new(target) {
                    agent_entries.entry(agent_target).or_default().extend(entries);
                }
            }
        }
    }

    sort_entries_longest_first(&mut host_entries);
    for entries in agent_entries.values_mut() {
        sort_entries_longest_first(entries);
    }

    LoadedDictionaries {
        host_entries,
        agent_entries,
    }
}

fn sort_entries_longest_first(entries: &mut [HoverEntry]) {
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.en_chars.len()));
}

fn has_newline(text: &str) -> bool {
    text.contains('\n') || text.contains('\r')
}

fn is_valid_slash_command(en: &str) -> bool {
    let mut chars = en.chars();
    if chars.next() != Some('/') {
        return false;
    }
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Root,
    Meta,
    Entry,
    Other,
}

pub(crate) fn validate_dictionary_toml(content: &str) -> Result<usize, String> {
    let Some((_, _, entries)) = parse_dictionary_toml(content) else {
        return Err("invalid dictionary TOML schema or [meta] section".to_string());
    };
    if entries.is_empty() {
        return Err("dictionary contains no valid [[entries]]".to_string());
    }
    Ok(entries.len())
}

fn parse_dictionary_toml(content: &str) -> Option<(DictKind, String, Vec<HoverEntry>)> {
    let mut parser = TomlScanner::new(content);
    let mut section = Section::Root;
    let mut meta: HashMap<String, String> = HashMap::new();
    let mut raw_entries: Vec<HashMap<String, String>> = Vec::new();

    while parser.skip_ws_and_comments() {
        if parser.eat_str("[[") {
            let header = parser.parse_header_name("]]")?;
            parser.skip_horizontal_ws_and_comment_to_eol()?;
            if header == "entries" {
                section = Section::Entry;
                raw_entries.push(HashMap::new());
            } else {
                section = Section::Other;
            }
            continue;
        }

        if parser.eat_str("[") {
            let header = parser.parse_header_name("]")?;
            parser.skip_horizontal_ws_and_comment_to_eol()?;
            section = if header == "meta" {
                Section::Meta
            } else {
                Section::Other
            };
            continue;
        }

        let key = parser.parse_key()?;
        parser.skip_inline_ws();
        if !parser.eat_str("=") {
            return None;
        }
        parser.skip_inline_ws();
        let maybe_str = parser.parse_value()?;
        parser.skip_horizontal_ws_and_comment_to_eol()?;

        if let Some(val) = maybe_str {
            match section {
                Section::Meta => {
                    meta.insert(key, val);
                }
                Section::Entry => {
                    if let Some(cur) = raw_entries.last_mut() {
                        cur.insert(key, val);
                    }
                }
                Section::Root | Section::Other => {}
            }
        }
    }

    let kind = match meta.get("kind").map(String::as_str) {
        Some("host") => DictKind::Host,
        Some("agent") => DictKind::Agent,
        _ => return None,
    };
    let target = meta.get("target")?.trim().to_ascii_lowercase();
    if target.is_empty() || (kind == DictKind::Host && target != "herdr") {
        return None;
    }

    let mut entries = Vec::with_capacity(raw_entries.len());
    for mut map in raw_entries {
        let en = map.remove("en").unwrap_or_default();
        let zh_raw = map.remove("zh").unwrap_or_default();
        let detail_raw = map.remove("detail").unwrap_or_default();
        let usage_raw = map.remove("usage").unwrap_or_default();
        let desc_raw = map.remove("en_desc_prefix").unwrap_or_default();

        if en.is_empty() || en != en.trim() || has_newline(&en) {
            continue;
        }
        if kind == DictKind::Agent && !is_valid_slash_command(&en) {
            continue;
        }
        if has_newline(&zh_raw)
            || has_newline(&detail_raw)
            || has_newline(&usage_raw)
            || has_newline(&desc_raw)
        {
            continue;
        }

        let zh = zh_raw.trim().to_string();
        if zh.is_empty() {
            continue;
        }

        let en_chars: Vec<char> = en.chars().collect();
        let en_desc_prefix_chars: Vec<char> = desc_raw.trim().chars().collect();
        entries.push(HoverEntry {
            en,
            en_chars,
            en_desc_prefix_chars,
            zh,
            detail: detail_raw.trim().to_string(),
            usage: usage_raw.trim().to_string(),
        });
    }

    Some((kind, target, entries))
}

struct TomlScanner<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> TomlScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn eat_str(&mut self, prefix: &str) -> bool {
        if self.rest().starts_with(prefix) {
            self.pos += prefix.len();
            true
        } else {
            false
        }
    }

    fn skip_inline_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.bump();
        }
    }

    fn skip_ws_and_comments(&mut self) -> bool {
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\r' | '\n')) {
                self.bump();
            }
            if self.peek() == Some('#') {
                while let Some(ch) = self.bump() {
                    if ch == '\n' {
                        break;
                    }
                }
                continue;
            }
            return self.pos < self.src.len();
        }
    }

    fn skip_horizontal_ws_and_comment_to_eol(&mut self) -> Option<()> {
        self.skip_inline_ws();
        match self.peek() {
            None => Some(()),
            Some('\n') => {
                self.bump();
                Some(())
            }
            Some('\r') => {
                self.bump();
                let _ = self.eat_str("\n");
                Some(())
            }
            Some('#') => {
                while let Some(ch) = self.bump() {
                    if ch == '\n' {
                        break;
                    }
                }
                Some(())
            }
            Some(_) => None,
        }
    }

    fn parse_header_name(&mut self, closing: &str) -> Option<String> {
        self.skip_inline_ws();
        let key = self.parse_key()?;
        self.skip_inline_ws();
        if self.eat_str(closing) {
            Some(key)
        } else {
            None
        }
    }

    fn parse_key(&mut self) -> Option<String> {
        match self.peek()? {
            '"' => {
                self.bump();
                self.parse_basic_string(false)
            }
            '\'' => {
                self.bump();
                self.parse_literal_string(false)
            }
            _ => {
                let start = self.pos;
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
                        self.bump();
                    } else {
                        break;
                    }
                }
                if self.pos == start {
                    None
                } else {
                    Some(self.src[start..self.pos].to_string())
                }
            }
        }
    }

    /// Parses a TOML value. Returns `Some(Some(string))` for string values,
    /// `Some(None)` for valid non-string values (booleans, numbers, arrays, inline tables),
    /// or `None` on syntax error.
    fn parse_value(&mut self) -> Option<Option<String>> {
        if self.eat_str("\"\"\"") {
            return self.parse_basic_string(true).map(Some);
        }
        if self.eat_str("'''") {
            return self.parse_literal_string(true).map(Some);
        }
        if self.eat_str("\"") {
            return self.parse_basic_string(false).map(Some);
        }
        if self.eat_str("'") {
            return self.parse_literal_string(false).map(Some);
        }
        if self.peek() == Some('[') {
            self.skip_balanced('[', ']')?;
            return Some(None);
        }
        if self.peek() == Some('{') {
            self.skip_balanced('{', '}')?;
            return Some(None);
        }

        let start = self.pos;
        while let Some(ch) = self.peek() {
            if matches!(ch, ' ' | '\t' | '\r' | '\n' | '#') {
                break;
            }
            self.bump();
        }
        if self.pos == start {
            None
        } else {
            Some(None)
        }
    }

    fn skip_balanced(&mut self, open: char, close: char) -> Option<()> {
        let mut depth = 0usize;
        while let Some(ch) = self.peek() {
            if ch == '"' || ch == '\'' {
                let _ = self.parse_value()?;
                continue;
            }
            self.bump();
            if ch == '#' {
                while let Some(c) = self.bump() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if ch == open {
                depth += 1;
            } else if ch == close {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(());
                }
            }
        }
        None
    }

    fn eat_initial_multiline_newline(&mut self) {
        if self.eat_str("\r\n") {
            return;
        }
        let _ = self.eat_str("\n");
    }

    fn parse_literal_string(&mut self, multiline: bool) -> Option<String> {
        if multiline {
            self.eat_initial_multiline_newline();
        }
        let mut out = String::new();
        loop {
            if multiline && self.eat_str("'''") {
                while self.eat_str("'") {
                    out.push('\'');
                }
                return Some(out);
            }
            let ch = self.bump()?;
            if !multiline && ch == '\'' {
                return Some(out);
            }
            if !multiline && matches!(ch, '\n' | '\r') {
                return None;
            }
            out.push(ch);
        }
    }

    fn parse_basic_string(&mut self, multiline: bool) -> Option<String> {
        if multiline {
            self.eat_initial_multiline_newline();
        }
        let mut out = String::new();
        loop {
            if multiline && self.eat_str("\"\"\"") {
                while self.eat_str("\"") {
                    out.push('"');
                }
                return Some(out);
            }
            let ch = self.bump()?;
            if !multiline && ch == '"' {
                return Some(out);
            }
            if !multiline && matches!(ch, '\n' | '\r') {
                return None;
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }

            if multiline {
                self.skip_inline_ws();
                if self.eat_str("\r\n") || self.eat_str("\n") {
                    while matches!(self.peek(), Some(' ' | '\t' | '\r' | '\n')) {
                        self.bump();
                    }
                    continue;
                }
            }

            match self.bump()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => out.push(self.parse_hex_scalar(4)?),
                'U' => out.push(self.parse_hex_scalar(8)?),
                _ => return None,
            }
        }
    }

    fn parse_hex_scalar(&mut self, digits: usize) -> Option<char> {
        let mut hex = String::with_capacity(digits);
        for _ in 0..digits {
            hex.push(self.bump()?);
        }
        let cp = u32::from_str_radix(&hex, 16).ok()?;
        char::from_u32(cp)
    }
}
