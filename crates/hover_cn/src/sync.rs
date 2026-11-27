use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::config::{
    HoverConfig, default_config_path, default_dict_dir, trimmed_non_empty,
};
use super::dict::validate_dictionary_toml;

pub const MANIFEST_FILENAME: &str = "manifest.txt";

pub trait RemoteFetcher {
    fn fetch_text(&self, url: &str) -> Result<String, String>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemHttpFetcher;

impl RemoteFetcher for SystemHttpFetcher {
    fn fetch_text(&self, url: &str) -> Result<String, String> {
        let curl_result = Command::new("curl")
            .args(["-fsSL", "--connect-timeout", "10", "--max-time", "30", url])
            .output();

        match curl_result {
            Ok(output) => decode_command_output("curl", url, output),
            Err(err) if err.kind() == ErrorKind::NotFound => {
                let wget_result = Command::new("wget")
                    .args(["-qO-", "--timeout=15", url])
                    .output();
                match wget_result {
                    Ok(output) => decode_command_output("wget", url, output),
                    Err(wget_err) => Err(format!(
                        "词典同步失败：系统缺少 curl 与 wget（curl: {err}; wget: {wget_err}）"
                    )),
                }
            }
            Err(err) => Err(format!("词典同步失败：无法启动 curl 拉取 {url}（{err}）")),
        }
    }
}

fn decode_command_output(
    tool: &str,
    url: &str,
    output: std::process::Output,
) -> Result<String, String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        };
        return Err(format!("词典同步失败（{tool} 拉取 {url} 出错）：{detail}"));
    }
    String::from_utf8(output.stdout)
        .map_err(|err| format!("词典同步失败（{url} 响应不是有效 UTF-8）：{err}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub base_url: String,
    pub synced_files: Vec<String>,
    pub entry_count: usize,
}

pub fn sync_dictionaries_to_dir<F: RemoteFetcher>(
    raw_base_url: &str,
    dict_dir: &Path,
    fetcher: &F,
) -> Result<SyncReport, String> {
    let base_url = normalize_base_url(raw_base_url)?;
    let manifest_url = format!("{base_url}/{MANIFEST_FILENAME}");
    let manifest_text = fetcher
        .fetch_text(&manifest_url)
        .map_err(|err| format!("拉取词典清单 {manifest_url} 失败：{err}"))?;

    let filenames = parse_manifest(&manifest_text)?;

    let mut staged: Vec<(String, String)> = Vec::with_capacity(filenames.len());
    let mut entry_count = 0usize;
    for filename in &filenames {
        let file_url = format!("{base_url}/{filename}");
        let body = fetcher
            .fetch_text(&file_url)
            .map_err(|err| format!("拉取词典 {file_url} 失败：{err}"))?;
        let count = validate_dictionary_toml(&body)
            .map_err(|err| format!("校验远端词典 {filename} 失败（已中止并保留本地缓存）：{err}"))?;
        entry_count += count;
        staged.push((filename.clone(), body));
    }

    commit_staged_dictionaries(dict_dir, &staged)?;

    Ok(SyncReport {
        base_url,
        synced_files: filenames,
        entry_count,
    })
}

pub fn run_sync_cli(
    config_path: &Path,
    dict_dir: &Path,
    override_base_url: Option<&str>,
) -> Result<SyncReport, String> {
    let fetcher = SystemHttpFetcher;
    run_sync_cli_with(config_path, dict_dir, override_base_url, &fetcher)
}

pub fn run_sync_cli_with<F: RemoteFetcher>(
    config_path: &Path,
    dict_dir: &Path,
    override_base_url: Option<&str>,
    fetcher: &F,
) -> Result<SyncReport, String> {
    let config = HoverConfig::load(config_path);
    let base_url =
        trimmed_non_empty(override_base_url).unwrap_or_else(|| config.effective_sync_base_url());
    sync_dictionaries_to_dir(base_url, dict_dir, fetcher)
}

const SYNC_DICTS_USAGE: &str = "usage: herdr sync-dicts [--url <base-url>]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncCliOutput {
    pub exit_code: i32,
    pub message: String,
}

impl SyncCliOutput {
    fn new(exit_code: i32, message: impl Into<String>) -> Self {
        Self {
            exit_code,
            message: message.into(),
        }
    }
}

pub fn execute_sync_dicts_args(args: &[String]) -> i32 {
    let fetcher = SystemHttpFetcher;
    let config_path = default_config_path();
    let dict_dir = default_dict_dir();
    let output = execute_sync_dicts_args_with(args, &config_path, &dict_dir, &fetcher);
    if output.exit_code == 0 {
        println!("{}", output.message);
    } else {
        eprintln!("{}", output.message);
    }
    output.exit_code
}

pub fn execute_sync_dicts_args_with<F: RemoteFetcher>(
    args: &[String],
    config_path: &Path,
    dict_dir: &Path,
    fetcher: &F,
) -> SyncCliOutput {
    let mut override_url: Option<String> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "-h" | "--help" | "help" => {
                return SyncCliOutput::new(
                    0,
                    format!(
                        "{SYNC_DICTS_USAGE}\n\n从公开仓库（或 herdr-cn.toml 中的 sync_base_url）免鉴权同步中文悬停词典至本地缓存目录。"
                    ),
                );
            }
            "--url" => {
                let Some(val) = args.get(idx + 1) else {
                    return SyncCliOutput::new(
                        2,
                        format!("error: --url requires a value\n{SYNC_DICTS_USAGE}"),
                    );
                };
                override_url = Some(val.clone());
                idx += 2;
            }
            other if other.starts_with("--url=") => {
                override_url = Some(other["--url=".len()..].to_string());
                idx += 1;
            }
            other => {
                return SyncCliOutput::new(
                    2,
                    format!("error: unknown sync-dicts option: {other}\n{SYNC_DICTS_USAGE}"),
                );
            }
        }
    }

    match run_sync_cli_with(config_path, dict_dir, override_url.as_deref(), fetcher) {
        Ok(report) => SyncCliOutput::new(
            0,
            format!(
                "已从 {} 同步 {} 个词典文件（共 {} 条释义）至 {}",
                report.base_url,
                report.synced_files.len(),
                report.entry_count,
                dict_dir.display()
            ),
        ),
        Err(err) => SyncCliOutput::new(1, err),
    }
}

fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("词典同步地址不能为空".to_string());
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(format!(
            "无效的词典同步地址前缀（需为无空白的 http:// 或 https:// URL）：{raw}"
        ));
    }
    Ok(trimmed.to_string())
}

fn parse_manifest(content: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !is_safe_dict_filename(line) {
            return Err(format!(
                "词典清单包含非法文件名（已拒绝并保留本地缓存）：{line}"
            ));
        }
        if seen.insert(line.to_string()) {
            files.push(line.to_string());
        }
    }

    if files.is_empty() {
        return Err("词典清单为空（已中止并保留本地缓存）".to_string());
    }
    Ok(files)
}

fn is_safe_dict_filename(name: &str) -> bool {
    if !name.ends_with(".toml") || name.starts_with('.') {
        return false;
    }
    let stem = &name[..name.len() - ".toml".len()];
    if stem.is_empty() {
        return false;
    }
    stem.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

fn commit_staged_dictionaries(dict_dir: &Path, staged: &[(String, String)]) -> Result<(), String> {
    fs::create_dir_all(dict_dir).map_err(|err| {
        format!(
            "无法创建本地词典目录 {}：{err}",
            dict_dir.display()
        )
    })?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();

    let mut temp_pairs = Vec::with_capacity(staged.len());
    for (idx, (filename, body)) in staged.iter().enumerate() {
        let tmp_path = dict_dir.join(format!(".{filename}.sync.{pid}.{nonce}.{idx}.tmp"));
        if let Err(err) = fs::write(&tmp_path, body) {
            for (created, _) in &temp_pairs {
                let _ = fs::remove_file(created);
            }
            return Err(format!(
                "写入词典暂存文件 {} 失败（原有本地缓存未被修改）：{err}",
                tmp_path.display()
            ));
        }
        temp_pairs.push((tmp_path, dict_dir.join(filename)));
    }

    let mut backups: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)> =
        Vec::with_capacity(temp_pairs.len());
    for (idx, (tmp_path, final_path)) in temp_pairs.iter().enumerate() {
        let backup_path = if final_path.exists() {
            let bak = dict_dir.join(format!(".sync.bak.{pid}.{nonce}.{idx}"));
            if let Err(err) = fs::rename(final_path, &bak) {
                rollback_committed(&backups, &temp_pairs);
                return Err(format!(
                    "备份原有词典 {} 失败（已回滚）：{err}",
                    final_path.display()
                ));
            }
            Some(bak)
        } else {
            None
        };

        if let Err(err) = fs::rename(tmp_path, final_path) {
            if let Some(bak) = &backup_path {
                let _ = fs::rename(bak, final_path);
            }
            rollback_committed(&backups, &temp_pairs);
            return Err(format!(
                "替换本地词典 {} 失败（已回滚）：{err}",
                final_path.display()
            ));
        }
        backups.push((final_path.clone(), backup_path));
    }

    for (_, maybe_bak) in backups {
        if let Some(bak) = maybe_bak {
            let _ = fs::remove_file(bak);
        }
    }

    Ok(())
}

fn rollback_committed(
    committed: &[(std::path::PathBuf, Option<std::path::PathBuf>)],
    temp_pairs: &[(std::path::PathBuf, std::path::PathBuf)],
) {
    for (final_path, maybe_bak) in committed.iter().rev() {
        match maybe_bak {
            Some(bak) => {
                let _ = fs::rename(bak, final_path);
            }
            None => {
                let _ = fs::remove_file(final_path);
            }
        }
    }
    for (tmp_path, _) in temp_pairs {
        let _ = fs::remove_file(tmp_path);
    }
}
