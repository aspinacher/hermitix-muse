//! profile 配置：~/.muse/config.toml 的极简 TOML 子集读写（注释/字符串/整数/字符串数组）。
//! 解析优先级（高 → 低）：命令行 flag > 环境变量（MUSE_SERVER_URL/MUSE_TOKEN/MUSE_PROFILE）
//! > profile defaults > 内置缺省（仅输出格式 human，见 docs/三端使用方式设计.md §5.4/§5.5）。

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// 退出码 2 的携带者：用法/本地配置错误（调用方转 stderr 摘要）。
#[derive(Debug)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct MuseConfig {
    pub default_profile: Option<String>,
    pub profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub server: Option<String>,
    pub token: Option<String>,
    pub defaults: Defaults,
}

#[derive(Debug, Clone, Default)]
pub struct Defaults {
    pub categories: Vec<String>,
    pub rounds: Option<u32>,
    pub format: Option<String>,
}

/// 解析后的有效配置（优先级合并产物）。
#[derive(Debug, Clone)]
pub struct Resolved {
    pub server: Option<String>,
    pub token: Option<String>,
    pub default_categories: Vec<String>,
    pub default_rounds: Option<u32>,
    /// 输出格式缺省（展示层参数，文档明列 human 为默认）。
    pub default_format: String,
}

/// 默认配置文件路径：~/.muse/config.toml（MUSE_CONFIG_PATH / --config 可覆盖）。
pub fn default_config_path() -> PathBuf {
    if let Some(home) = env::var_os("USERPROFILE") {
        return PathBuf::from(home).join(".muse").join("config.toml");
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".muse").join("config.toml");
    }
    PathBuf::from(".muse").join("config.toml")
}

impl MuseConfig {
    /// 读取配置文件；不存在返回空配置（调用方决定是否显式失败）。
    pub fn load(path: &Path) -> Result<MuseConfig, UsageError> {
        match fs::read_to_string(path) {
            Ok(text) => parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(MuseConfig::default()),
            Err(error) => Err(UsageError(format!("读取配置文件失败（{}）：{error}", path.display()))),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), UsageError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                UsageError(format!("创建配置目录失败（{}）：{error}", parent.display()))
            })?;
        }
        fs::write(path, serialize(self))
            .map_err(|error| UsageError(format!("写入配置文件失败（{}）：{error}", path.display())))
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.get(name)
    }

    pub fn profile_mut(&mut self, name: &str) -> &mut Profile {
        self.profiles.entry(name.to_string()).or_default()
    }
}

/// 密钥脱敏：${ENV} 插值形式原样（不含明文）；<=8 位全掩码；否则前 4 + *** + 后 2。
pub fn mask_token(value: &str) -> String {
    if value.starts_with("${") && value.ends_with('}') {
        return value.to_string();
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 2..].iter().collect();
    format!("{head}***{tail}")
}

/// ${ENV_VAR} 插值展开；非插值原样返回。
pub fn expand_env(value: &str) -> String {
    if let Some(name) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
        if !name.is_empty() {
            return env::var(name).unwrap_or_default();
        }
    }
    value.to_string()
}

// ---- 极简 TOML 子集解析（仅本文结构：顶层键 + [section.path] + key = value） ----

fn parse(text: &str) -> Result<MuseConfig, UsageError> {
    fn string_value(value: &str) -> Result<String, String> {
        parse_string(value).ok_or_else(|| format!("不是合法字符串值：{value}"))
    }

    let mut config = MuseConfig::default();
    // 当前 section 路径（空 = 顶层）；profiles.<name> 或 profiles.<name>.defaults
    let mut section: Vec<String> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            // 段名是裸标识符（[profiles.<name>] / [profiles.<name>.defaults]），不带引号
            section = header.split('.').map(|part| part.trim().to_string()).collect();
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| UsageError(format!("配置第 {} 行：缺少 '=' 分隔符", index + 1)))?;
        // 键名为裸标识符；仅值侧按 TOML 字符串语法解析
        let key = key.trim().to_string();
        let line_error = |message: String| UsageError(format!("配置第 {} 行：{message}", index + 1));
        if section.is_empty() {
            match key.as_str() {
                "default_profile" => {
                    config.default_profile = Some(string_value(value.trim()).map_err(|error| line_error(error))?);
                }
                other => return Err(line_error(format!("未知顶层键：{other}"))),
            }
            continue;
        }
        // [profiles.<name>] 段
        if section.len() == 2 && section[0] == "profiles" {
            let profile = config.profile_mut(&section[1]);
            match key.as_str() {
                "server" => {
                    profile.server = Some(string_value(value.trim()).map_err(|error| line_error(error))?)
                }
                "token" => {
                    profile.token = Some(string_value(value.trim()).map_err(|error| line_error(error))?)
                }
                other => return Err(line_error(format!("未知 profile 键：{other}"))),
            }
            continue;
        }
        // [profiles.<name>.defaults] 段
        if section.len() == 3 && section[0] == "profiles" && section[2] == "defaults" {
            let profile = config.profile_mut(&section[1]);
            match key.as_str() {
                "categories" => {
                    profile.defaults.categories =
                        parse_string_array(value.trim()).map_err(|error| line_error(error))?
                }
                "rounds" => {
                    profile.defaults.rounds =
                        Some(value.trim().parse::<u32>().map_err(|_| line_error("rounds 需为整数".into()))?)
                }
                "format" => {
                    profile.defaults.format = Some(string_value(value.trim()).map_err(|error| line_error(error))?)
                }
                other => return Err(line_error(format!("未知 defaults 键：{other}"))),
            }
            continue;
        }
        return Err(line_error(format!(
            "不支持的段：[{}]（仅支持顶层键与 [profiles.<name>] / [profiles.<name>.defaults]）",
            section.join(".")
        )));
    }
    Ok(config)
}

fn serialize(config: &MuseConfig) -> String {
    let mut out = String::from("# musectl 配置（由 musectl config set 写回；token 支持 \"${ENV_VAR}\" 插值，不明文落盘）\n");
    match &config.default_profile {
        Some(name) => out.push_str(&format!("default_profile = \"{}\"\n", escape(name))),
        None => out.push_str("default_profile = \"default\"\n"),
    }
    for (name, profile) in &config.profiles {
        out.push_str(&format!("\n[profiles.{}]\n", escape(name)));
        if let Some(server) = &profile.server {
            out.push_str(&format!("server = \"{}\"\n", escape(server)));
        }
        if let Some(token) = &profile.token {
            out.push_str(&format!("token = \"{}\"\n", escape(token)));
        }
        let defaults = &profile.defaults;
        if !defaults.categories.is_empty() || defaults.rounds.is_some() || defaults.format.is_some() {
            out.push_str(&format!("\n[profiles.{}.defaults]\n", escape(name)));
            if !defaults.categories.is_empty() {
                out.push_str(&format!(
                    "categories = [{}]\n",
                    defaults
                        .categories
                        .iter()
                        .map(|item| format!("\"{}\"", escape(item)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if let Some(rounds) = defaults.rounds {
                out.push_str(&format!("rounds = {rounds}\n"));
            }
            if let Some(format) = &defaults.format {
                out.push_str(&format!("format = \"{}\"\n", escape(format)));
            }
        }
    }
    out
}


fn parse_string(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            _ => return None,
        }
    }
    Some(out)
}

fn parse_string_array(value: &str) -> Result<Vec<String>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("不是合法数组：{value}"))?;
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    inner
        .split(',')
        .map(|item| parse_string(item.trim()).ok_or_else(|| format!("数组元素不是合法字符串：{item}")))
        .collect()
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// profile 名：默认取 default_profile；空/不存在按 "default"。
pub fn profile_name(config: &MuseConfig) -> String {
    config
        .default_profile
        .clone()
        .unwrap_or_else(|| "default".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_documented_config_shape() {
        let text = r#"# 注释行
default_profile = "local"

[profiles.local]
server = "http://127.0.0.1:18765"
token = "${MUSE_TOKEN}"

[profiles.local.defaults]
categories = ["fictional-character", "weapon"]
rounds = 3
format = "human"

[profiles.ci]
server = "http://ci:9000"
"#;
        let config = parse(text).unwrap();
        assert_eq!(config.default_profile.as_deref(), Some("local"));
        let local = config.profile("local").unwrap();
        assert_eq!(local.server.as_deref(), Some("http://127.0.0.1:18765"));
        assert_eq!(local.token.as_deref(), Some("${MUSE_TOKEN}"));
        assert_eq!(local.defaults.categories, vec!["fictional-character", "weapon"]);
        assert_eq!(local.defaults.rounds, Some(3));
        assert_eq!(local.defaults.format.as_deref(), Some("human"));
        assert!(config.profile("ci").is_some());
    }

    #[test]
    fn round_trips_through_serializer() {
        let mut config = MuseConfig::default();
        config.default_profile = Some("local".into());
        let profile = config.profile_mut("local");
        profile.server = Some("http://127.0.0.1:18765".into());
        profile.token = Some("${MUSE_TOKEN}".into());
        profile.defaults.categories = vec!["character".into(), "weapon".into()];
        profile.defaults.rounds = Some(5);
        profile.defaults.format = Some("text".into());
        let text = serialize(&config);
        let parsed = parse(&text).unwrap();
        assert_eq!(parsed.default_profile.as_deref(), Some("local"));
        let local = parsed.profile("local").unwrap();
        assert_eq!(local.server.as_deref(), Some("http://127.0.0.1:18765"));
        assert_eq!(local.token.as_deref(), Some("${MUSE_TOKEN}"));
        assert_eq!(local.defaults.rounds, Some(5));
        assert_eq!(local.defaults.format.as_deref(), Some("text"));
    }

    #[test]
    fn masks_token_and_expands_env() {
        assert_eq!(mask_token("${MUSE_TOKEN}"), "${MUSE_TOKEN}");
        assert_eq!(mask_token("short"), "*****");
        assert_eq!(mask_token("muse-dev-token"), "muse***en");
        env::set_var("MUSE_TEST_TOKEN_PROBE", "expanded-value");
        assert_eq!(expand_env("${MUSE_TEST_TOKEN_PROBE}"), "expanded-value");
        assert_eq!(expand_env("plain"), "plain");
    }

    #[test]
    fn rejects_unknown_sections_and_keys() {
        assert!(parse("unknown = \"x\"\n").is_err());
        assert!(parse("[profiles.a]\nbogus = \"x\"\n").is_err());
        assert!(parse("[other.section]\nserver = \"x\"\n").is_err());
    }
}