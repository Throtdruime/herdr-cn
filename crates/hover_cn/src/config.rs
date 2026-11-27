use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CONFIG_FILENAME: &str = "herdr-cn.toml";
pub const DEFAULT_TOGGLE_KEY: &str = "t";
pub const DEFAULT_SYNC_KEY: &str = "S";
pub const DEFAULT_SYNC_BASE_URL: &str =
    "https://raw.githubusercontent.com/Throtdruime/herdr-cn/main/dicts";
pub const CN_REPO_RELEASES_URL: &str = "https://github.com/Throtdruime/herdr-cn/releases";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoverMode {
    pub host_enabled: bool,
    pub agent_enabled: bool,
}

impl HoverMode {
    pub const fn new(host_enabled: bool, agent_enabled: bool) -> Self {
        Self {
            host_enabled,
            agent_enabled,
        }
    }

    pub const fn all_enabled() -> Self {
        Self::new(true, true)
    }

    pub const fn host_only() -> Self {
        Self::new(true, false)
    }

    pub const fn agent_only() -> Self {
        Self::new(false, true)
    }

    pub const fn all_disabled() -> Self {
        Self::new(false, false)
    }

    pub const fn is_active(self) -> bool {
        self.host_enabled || self.agent_enabled
    }

    pub const fn bar_height(self) -> u16 {
        if self.is_active() { 1 } else { 0 }
    }

    pub const fn cycle(self) -> Self {
        match (self.host_enabled, self.agent_enabled) {
            (true, true) => Self::host_only(),
            (true, false) => Self::agent_only(),
            (false, true) => Self::all_disabled(),
            (false, false) => Self::all_enabled(),
        }
    }

    pub const fn status_label(self) -> &'static str {
        match (self.host_enabled, self.agent_enabled) {
            (true, true) => "悬停译文：宿主+代理",
            (true, false) => "悬停译文：仅宿主",
            (false, true) => "悬停译文：仅代理",
            (false, false) => "",
        }
    }
}

impl Default for HoverMode {
    fn default() -> Self {
        Self::all_enabled()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverConfig {
    pub host_enabled: bool,
    pub agent_enabled: bool,
    pub toggle_key: String,
    pub sync_key: String,
    pub sync_base_url: Option<String>,
}

impl Default for HoverConfig {
    fn default() -> Self {
        Self {
            host_enabled: true,
            agent_enabled: true,
            toggle_key: DEFAULT_TOGGLE_KEY.to_string(),
            sync_key: DEFAULT_SYNC_KEY.to_string(),
            sync_base_url: None,
        }
    }
}

impl HoverConfig {
    pub fn mode(&self) -> HoverMode {
        HoverMode::new(self.host_enabled, self.agent_enabled)
    }

    pub fn set_mode(&mut self, mode: HoverMode) {
        self.host_enabled = mode.host_enabled;
        self.agent_enabled = mode.agent_enabled;
    }

    pub fn effective_sync_base_url(&self) -> &str {
        trimmed_non_empty(self.sync_base_url.as_deref()).unwrap_or(DEFAULT_SYNC_BASE_URL)
    }

    pub fn load(path: &Path) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        parse_config_toml(&content)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|err| {
                    format!("failed to create config directory {}: {err}", parent.display())
                })?;
            }
        }

        let serialized = serialize_config_toml(self);
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(CONFIG_FILENAME);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path = parent.join(format!(
            ".{file_name}.tmp.{}.{nonce}",
            std::process::id()
        ));

        fs::write(&tmp_path, serialized)
            .map_err(|err| format!("failed to write temp config {}: {err}", tmp_path.display()))?;
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to persist config {}: {err}",
                path.display()
            ));
        }
        Ok(())
    }
}

pub fn default_config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let xdg_path = PathBuf::from(xdg);
        if !xdg_path.as_os_str().is_empty() {
            return xdg_path.join("herdr");
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("herdr");
    }
    PathBuf::from(".config").join("herdr")
}

pub fn default_config_path() -> PathBuf {
    default_config_dir().join(CONFIG_FILENAME)
}

pub fn default_dict_dir() -> PathBuf {
    default_config_dir().join("dicts")
}

pub(crate) fn trimmed_non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn serialize_config_toml(cfg: &HoverConfig) -> String {
    let mut out = String::new();
    out.push_str("# herdr-cn personal configuration (isolated from upstream herdr config.toml)\n");
    out.push_str(&format!("host_enabled = {}\n", cfg.host_enabled));
    out.push_str(&format!("agent_enabled = {}\n", cfg.agent_enabled));
    out.push_str(&format!(
        "toggle_key = \"{}\"\n",
        escape_toml_basic_string(&cfg.toggle_key)
    ));
    out.push_str(&format!(
        "sync_key = \"{}\"\n",
        escape_toml_basic_string(&cfg.sync_key)
    ));
    if let Some(url) = trimmed_non_empty(cfg.sync_base_url.as_deref()) {
        out.push_str(&format!(
            "sync_base_url = \"{}\"\n",
            escape_toml_basic_string(url)
        ));
    }
    out
}

fn escape_toml_basic_string(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            c => escaped.push(c),
        }
    }
    escaped
}

fn parse_config_toml(content: &str) -> HoverConfig {
    let mut cfg = HoverConfig::default();
    let mut in_root_section = true;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_root_section = false;
            continue;
        }
        if !in_root_section {
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();

        match key {
            "host_enabled" => {
                if let Some(b) = parse_bool_value(val) {
                    cfg.host_enabled = b;
                }
            }
            "agent_enabled" => {
                if let Some(b) = parse_bool_value(val) {
                    cfg.agent_enabled = b;
                }
            }
            "toggle_key" => {
                if let Some(s) = parse_string_value(val) {
                    if !s.is_empty() {
                        cfg.toggle_key = s;
                    }
                }
            }
            "sync_key" => {
                if let Some(s) = parse_string_value(val) {
                    if !s.is_empty() {
                        cfg.sync_key = s;
                    }
                }
            }
            "sync_base_url" => {
                if let Some(s) = parse_string_value(val) {
                    cfg.sync_base_url = trimmed_non_empty(Some(&s)).map(str::to_string);
                }
            }
            _ => {}
        }
    }

    cfg
}

fn has_only_trailing_ws_or_comment(rest: &str) -> bool {
    let trimmed = rest.trim();
    trimmed.is_empty() || trimmed.starts_with('#')
}

fn parse_bool_value(raw: &str) -> Option<bool> {
    let token = raw.split('#').next().unwrap_or("").trim();
    match token {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_string_value(raw: &str) -> Option<String> {
    let mut chars = raw.chars();
    let quote = chars.next()?;
    if quote == '\'' {
        let mut out = String::new();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                return has_only_trailing_ws_or_comment(chars.as_str()).then_some(out);
            }
            out.push(ch);
        }
        return None;
    }
    if quote != '"' {
        return None;
    }

    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            return has_only_trailing_ws_or_comment(chars.as_str()).then_some(out);
        }
        if ch == '\\' {
            match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                _ => return None,
            }
        } else {
            out.push(ch);
        }
    }
    None
}
