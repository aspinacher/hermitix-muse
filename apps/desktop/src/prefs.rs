//! 界面偏好本地持久化（设置页「抽卡默认值」→ 抽卡页启动即用）：
//! 文件 = `%APPDATA%\hermitix-muse\ui-prefs.json`（环境变量 MUSE_UI_PREFS_PATH 可覆盖，
//! 用于测试隔离与绿色目录复验）。只存「用户显式保存过」的三个默认值；
//! 未保存的字段缺省（不写 null、读取时按缺省处理），恢复缺省 = 写空对象。

use std::path::PathBuf;

/// 已保存的抽卡默认值（None = 未保存，用服务端/应用缺省）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiPrefs {
    /// 默认组合轮数（保存时夹取在服务端 draw.count.min..max 内）。
    pub default_rounds: Option<u32>,
    /// 默认输出格式：markdown | json | text（服务端渲染三态）。
    pub default_format: Option<String>,
    /// 默认卡片布局：0 = 单列 / 1 = 网格 / 2 = 紧凑列表。
    pub default_layout: Option<u32>,
    /// 界面主题：light = 浅色（缺省）/ dark = 深色。
    pub theme: Option<String>,
}

fn prefs_path() -> PathBuf {
    if let Some(path) = std::env::var_os("MUSE_UI_PREFS_PATH") { return PathBuf::from(path); }
    let base = std::env::var_os("APPDATA").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("hermitix-muse").join("ui-prefs.json")
}

impl UiPrefs {
    /// 读取本地偏好；文件缺失/损坏一律按「未保存」处理（不阻塞启动，不报错）。
    pub fn load() -> Self {
        match std::fs::read_to_string(prefs_path()) {
            Ok(text) => Self::decode(&text),
            Err(_) => Self::default(),
        }
    }

    /// 写回本地偏好（自动建目录）；返回文件路径供设置页展示。
    pub fn save(&self) -> Result<PathBuf, String> {
        let path = prefs_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败：{error}"))?;
        }
        std::fs::write(&path, self.encode()).map_err(|error| format!("写入配置失败：{error}"))?;
        Ok(path)
    }

    /// 序列化为 camelCase JSON（未保存字段不出现，保持文件最小可读）。
    pub fn encode(&self) -> String {
        let mut payload = serde_json::Map::new();
        if let Some(rounds) = self.default_rounds {
            payload.insert("defaultRounds".to_string(), serde_json::json!(rounds));
        }
        if let Some(format) = &self.default_format {
            payload.insert("defaultFormat".to_string(), serde_json::json!(format));
        }
        if let Some(layout) = self.default_layout {
            payload.insert("defaultLayout".to_string(), serde_json::json!(layout));
        }
        if let Some(theme) = &self.theme {
            payload.insert("theme".to_string(), serde_json::json!(theme));
        }
        serde_json::to_string_pretty(&serde_json::Value::Object(payload)).unwrap_or_else(|_| "{}".to_string())
    }

    /// 反序列化；非法 JSON 或字段类型不符按缺省处理（坏文件不阻塞启动）。
    pub fn decode(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return Self::default() };
        Self {
            default_rounds: value.get("defaultRounds").and_then(|item| item.as_u64()).map(|item| item as u32),
            default_format: value.get("defaultFormat").and_then(|item| item.as_str()).map(str::to_string),
            default_layout: value.get("defaultLayout").and_then(|item| item.as_u64()).map(|item| item as u32),
            theme: value.get("theme").and_then(|item| item.as_str()).map(str::to_string),
        }
    }

    /// 格式字段合法性（markdown | json | text 之外的存档值忽略）。
    pub fn normalized_format(&self) -> Option<&'static str> {
        match self.default_format.as_deref() {
            Some("markdown") => Some("markdown"),
            Some("json") => Some("json"),
            Some("text") => Some("text"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_saved_fields_and_omits_unset() {
        let prefs = UiPrefs {
            default_rounds: Some(7),
            default_format: Some("json".to_string()),
            default_layout: Some(2),
            theme: None,
        };
        let decoded = UiPrefs::decode(&prefs.encode());
        assert_eq!(decoded, prefs);
        assert!(prefs.encode().contains("defaultRounds"));

        // 未保存字段不出现（文件最小化）
        let partial = UiPrefs { default_rounds: Some(5), default_format: None, default_layout: None, theme: None };
        // 主题 round-trip：dark/light 落盘后可读回；未保存（None）不落盘。
        for theme in [Some("dark".to_string()), Some("light".to_string())] {
            let prefs = UiPrefs { default_rounds: None, default_format: None, default_layout: None, theme: theme.clone() };
            assert_eq!(UiPrefs::decode(&prefs.encode()).theme, theme);
        }
        assert!(!UiPrefs::default().encode().contains("theme"), "未保存主题不应落盘");
        let encoded = partial.encode();
        assert!(!encoded.contains("defaultFormat"), "未保存字段不应落盘：{encoded}");
        assert_eq!(UiPrefs::decode(&encoded), partial);

        // 坏文件按缺省处理，不 panic
        assert_eq!(UiPrefs::decode("{ 不是 json"), UiPrefs::default());
        assert_eq!(UiPrefs::decode("{\"defaultRounds\": \"abc\"}").default_rounds, None);
    }

    #[test]
    fn normalized_format_rejects_unknown_values() {
        let prefs = UiPrefs { default_format: Some("xml".to_string()), ..UiPrefs::default() };
        assert_eq!(prefs.normalized_format(), None);
        let prefs = UiPrefs { default_format: Some("text".to_string()), ..UiPrefs::default() };
        assert_eq!(prefs.normalized_format(), Some("text"));
    }
}