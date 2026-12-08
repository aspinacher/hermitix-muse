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
    if let Some(path) = std::env::var_os("MUSE_UI_PREFS_PATH") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("hermitix-muse").join("ui-prefs.json")
}

impl UiPrefs {
    /// 读取本地偏好并报告损坏：返回（偏好, 损坏原因）。文件不存在 ⇒ (缺省, None)；存在但非法 JSON ⇒ (缺省, 原因)。
    ///
    /// 注：**文件存在但损坏**不再静默当「未保存」——那会让用户已保存的默认值无声丢失（QLT-02 静默失败 0 例）；
    /// 损坏信息在设置页提示（含「怎么办」），启动路径本身不阻塞。
    pub fn load_checked() -> (Self, Option<String>) {
        let path = prefs_path();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(error) => return (Self::default(), Some(format!("读取本机偏好失败（{}）：{error}", path.display()))),
        };
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) => (Self::from_value(&value), None),
            Err(error) => {
                (Self::default(), Some(format!("本机偏好文件已损坏（{}）：{error}；已按缺省启动，重新保存默认值可修复", path.display())))
            }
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

    /// 从已解析的 JSON 值取字段（字段类型不符按「未保存」处理）。
    fn from_value(value: &serde_json::Value) -> Self {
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
        let prefs = UiPrefs { default_rounds: Some(7), default_format: Some("json".to_string()), default_layout: Some(2), theme: None };
        let decoded = UiPrefs::from_value(&serde_json::from_str::<serde_json::Value>(&prefs.encode()).unwrap());
        assert_eq!(decoded, prefs);
        assert!(prefs.encode().contains("defaultRounds"));

        // 未保存字段不出现（文件最小化）
        let partial = UiPrefs { default_rounds: Some(5), default_format: None, default_layout: None, theme: None };
        // 主题 round-trip：dark/light 落盘后可读回；未保存（None）不落盘。
        for theme in [Some("dark".to_string()), Some("light".to_string())] {
            let prefs = UiPrefs { default_rounds: None, default_format: None, default_layout: None, theme: theme.clone() };
            assert_eq!(UiPrefs::from_value(&serde_json::from_str::<serde_json::Value>(&prefs.encode()).unwrap()).theme, theme);
        }
        assert!(!UiPrefs::default().encode().contains("theme"), "未保存主题不应落盘");
        let encoded = partial.encode();
        assert!(!encoded.contains("defaultFormat"), "未保存字段不应落盘：{encoded}");
        assert_eq!(UiPrefs::from_value(&serde_json::from_str::<serde_json::Value>(&encoded).unwrap()), partial);

        // 坏文件按缺省处理，不 panic
        assert_eq!(UiPrefs::from_value(&serde_json::json!({})), UiPrefs::default());
        assert_eq!(UiPrefs::from_value(&serde_json::json!({ "defaultRounds": "abc" })).default_rounds, None);
    }

    #[test]
    fn normalized_format_rejects_unknown_values() {
        let prefs = UiPrefs { default_format: Some("xml".to_string()), ..UiPrefs::default() };
        assert_eq!(prefs.normalized_format(), None);
        let prefs = UiPrefs { default_format: Some("text".to_string()), ..UiPrefs::default() };
        assert_eq!(prefs.normalized_format(), Some("text"));
    }

    /// 损坏诊断（QLT-02 静默失败 0 例）：文件缺失=正常「未保存」，文件存在但非法=必须报损坏。
    #[test]
    fn missing_file_is_not_damage_but_corrupt_file_is_reported() {
        let dir = std::env::temp_dir().join(format!("muse-ui-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        let path = dir.join("ui-prefs.json");
        std::env::set_var("MUSE_UI_PREFS_PATH", &path);

        // 正例：文件不存在 ⇒ 未保存，不是损坏。
        let (prefs, damage) = UiPrefs::load_checked();
        assert_eq!(prefs, UiPrefs::default());
        assert!(damage.is_none(), "文件不存在不应报损坏：{damage:?}");

        // 反例：文件存在但内容非法 ⇒ 必须报损坏（不得静默当「未保存」）。
        std::fs::write(&path, "{ 不是 json").expect("写坏文件");
        let (prefs, damage) = UiPrefs::load_checked();
        assert_eq!(prefs, UiPrefs::default());
        let message = damage.expect("损坏文件必须给出诊断");
        assert!(message.contains("损坏"), "诊断须说明损坏：{message}");
        assert!(message.contains("重新保存默认值"), "诊断须给出怎么办：{message}");

        // 修复后（重新保存合法内容）不再报损坏。
        let valid = UiPrefs { default_rounds: Some(6), ..UiPrefs::default() };
        valid.save().expect("保存修复");
        let (prefs, damage) = UiPrefs::load_checked();
        assert!(damage.is_none(), "修复后不应再报损坏：{damage:?}");
        assert_eq!(prefs.default_rounds, Some(6));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
