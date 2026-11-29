use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const CATEGORY_IDS: &[&str] = &[
    "character", "historical-figure", "weapon", "prop", "plant", "animal",
    "clothing", "attraction", "landmark", "world", "faction", "event",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    #[default]
    Markdown,
    Json,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub query: String,
    pub cached_count: u64,
    pub builtin_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: String,
    pub category: String,
    pub name: String,
    pub summary: String,
    pub source: String,
    pub source_url: Option<String>,
    pub tags: Vec<String>,
    #[serde(default)]
    pub owner_user_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawGroup {
    pub index: u32,
    pub items: Vec<Material>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawRequest {
    pub categories: Vec<String>,
    pub count: u32,
    pub format: OutputFormat,
    pub online: bool,
    pub query: Option<String>,
    pub seed: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawResponse {
    pub id: String,
    pub groups: Vec<DrawGroup>,
    pub format: OutputFormat,
    pub content: String,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub created_at: Option<String>,
    pub seed: i64,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub algorithm: String,
    #[serde(default)]
    pub catalog_fingerprint: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialInput {
    pub category: String,
    pub name: String,
    pub summary: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResponse {
    pub id: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub categories: Vec<String>,
    pub query: Option<String>,
    pub limit: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshResponse {
    pub categories: Vec<RefreshCategory>,
    pub refreshed_count: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshCategory {
    pub category: String,
    pub fetched: u32,
    pub stored: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum MuseError {
    #[error("抽卡参数无效：{0}")]
    Validation(String),
    #[error("输出结果失败：{0}")]
    Serialize(#[from] serde_json::Error),
}

pub fn validate_draw(categories: &[String], count: u32) -> Result<(), MuseError> {
    if categories.is_empty() || categories.len() > 8 {
        return Err(MuseError::Validation("请选择 1～8 个素材分类".into()));
    }
    if !(1..=20).contains(&count) {
        return Err(MuseError::Validation("组合数量必须在 1～20 之间".into()));
    }
    let unique: HashSet<_> = categories.iter().collect();
    if unique.len() != categories.len() {
        return Err(MuseError::Validation("同一分类不能重复选择".into()));
    }
    if let Some(invalid) = categories.iter().find(|id| !CATEGORY_IDS.contains(&id.as_str())) {
        return Err(MuseError::Validation(format!("未知素材分类：{invalid}")));
    }
    Ok(())
}

pub fn category_label(id: &str) -> &str {
    match id {
        "character" => "虚构人物",
        "historical-figure" => "历史名人",
        "weapon" => "武器",
        "prop" => "道具",
        "plant" => "植物",
        "animal" => "动物",
        "clothing" => "服装",
        "attraction" => "旅游景点",
        "landmark" => "名胜古迹",
        "world" => "虚构世界",
        "faction" => "势力组织",
        "event" => "情节事件",
        _ => "素材",
    }
}

pub fn render(groups: &[DrawGroup], format: OutputFormat) -> Result<String, MuseError> {
    match format {
        OutputFormat::Json => Ok(serde_json::to_string_pretty(&serde_json::json!({ "groups": groups }))?),
        OutputFormat::Markdown => {
            let mut out = String::new();
            for group in groups {
                out.push_str(&format!("# 灵感组合 {}\n\n", group.index));
                for item in &group.items {
                    out.push_str(&format!("## {}\n**{}**\n\n{}\n\n", category_label(&item.category), item.name, item.summary));
                    if !item.tags.is_empty() { out.push_str(&format!("- 标签：{}\n", item.tags.join("、"))); }
                    if let Some(url) = &item.source_url { out.push_str(&format!("- 来源：[{}]({})\n", item.source, url)); }
                    out.push('\n');
                }
            }
            Ok(out)
        }
        OutputFormat::Text => {
            let mut out = String::new();
            for group in groups {
                out.push_str(&format!("灵感组合 {}\n", group.index));
                for item in &group.items {
                    out.push_str(&format!("[{}] {}\n{}\n", category_label(&item.category), item.name, item.summary));
                    if !item.tags.is_empty() { out.push_str(&format!("标签：{}\n", item.tags.join("、"))); }
                    if let Some(url) = &item.source_url { out.push_str(&format!("来源：{} {}\n", item.source, url)); }
                    out.push('\n');
                }
            }
            Ok(out)
        }
    }
}
