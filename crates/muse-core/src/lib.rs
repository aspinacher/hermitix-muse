use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::HashSet;

/// 分类与业务配置全部来自服务端 /api/muse/bootstrap（数据库 muse_category / muse_setting），
/// 客户端不再持有固定分类常量、标签映射和业务上限。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub categories: Vec<Category>,
    pub settings: HashMap<String, i64>,
}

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
    #[serde(default)]
    pub content_kind: String,
}

impl Category {
    /// real=真实类（预埋/联网为主）；fiction=虚构类（预埋为主，池不足时回退生成）。
    pub fn is_fiction(&self) -> bool { self.content_kind == "fiction" }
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
    pub seed_batch: Option<String>,
    #[serde(default)]
    pub appearance: Option<String>,
    #[serde(default)]
    pub personality: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub abilities: Option<String>,
    #[serde(default)]
    pub habits: Option<String>,
    #[serde(default)]
    pub relations: Option<String>,
    /// 档案七·当前状态：人物处境/事态进展；未提供为空（旧记录无此字段反序列化为 None）。
    /// 约束：性别/生辰八字/星座/爱好/武力值/身高/体型/三围等未提供字段一律不得进入本结构或数据。
    #[serde(default)]
    pub current_status: Option<String>,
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
    #[serde(default)]
    pub categories: Vec<String>,
    pub count: u32,
    pub format: OutputFormat,
    pub online: bool,
    pub query: Option<String>,
    pub seed: Option<i64>,
    /// 抽卡目的 ID；与 categories 二选一，提供后从该目的的词条组合抽取。
    #[serde(default)]
    pub purpose_id: Option<String>,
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
    #[serde(default)]
    pub purpose_id: Option<String>,
    #[serde(default)]
    pub purpose_snapshot: Option<serde_json::Value>,
}

/// 抽卡目的配置：词条组合为其核心，term_ids 按用户配置顺序返回。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Purpose {
    pub id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub term_ids: Vec<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurposeInput {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub material_ids: Vec<String>,
}

fn default_true() -> bool { true }

/// 项目：抽卡目的的唯一归属对象；ARCHIVED 状态下名下目的冻结。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_active")]
    pub status: String,
    #[serde(default)]
    pub purpose_count: u32,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInput {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

fn default_active() -> String { "ACTIVE".to_string() }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialInput {
    pub category: String,
    pub name: String,
    pub summary: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub appearance: Option<String>,
    #[serde(default)]
    pub personality: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub abilities: Option<String>,
    #[serde(default)]
    pub habits: Option<String>,
    #[serde(default)]
    pub relations: Option<String>,
    /// 档案七·当前状态：可选；空视为不提供（用户自填合法，服务端与回退引擎不得编造）。
    #[serde(default)]
    pub current_status: Option<String>,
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

/// 上限来自 bootstrap 的数据库配置；分类合法性由服务端校验。
pub fn validate_draw(categories: &[String], count: u32, max_categories: u32, max_count: u32) -> Result<(), MuseError> {
    if categories.is_empty() || categories.len() > max_categories as usize {
        return Err(MuseError::Validation(format!("请选择 1～{max_categories} 个素材分类")));
    }
    if count < 1 || count > max_count {
        return Err(MuseError::Validation(format!("组合数量必须在 1～{max_count} 之间")));
    }
    let unique: HashSet<_> = categories.iter().collect();
    if unique.len() != categories.len() {
        return Err(MuseError::Validation("同一分类不能重复选择".into()));
    }
    Ok(())
}

/// 分类显示名：labels 缺失该分类时回退为 ID 本身（兼容旧历史记录）。
fn label_of<'a>(labels: &'a HashMap<String, String>, id: &'a str) -> &'a str {
    labels.get(id).map(String::as_str).unwrap_or(id)
}

pub fn render(groups: &[DrawGroup], format: OutputFormat, labels: &HashMap<String, String>) -> Result<String, MuseError> {
    match format {
        OutputFormat::Json => Ok(serde_json::to_string_pretty(&serde_json::json!({ "groups": groups }))?),
        OutputFormat::Markdown => {
            let mut out = String::new();
            for group in groups {
                out.push_str(&format!("# 灵感组合 {}\n\n", group.index));
                for item in &group.items {
                    out.push_str(&format!("## {}\n**{}**\n\n{}\n\n", label_of(labels, &item.category), item.name, item.summary));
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
                    out.push_str(&format!("[{}] {}\n{}\n", label_of(labels, &item.category), item.name, item.summary));
                    if !item.tags.is_empty() { out.push_str(&format!("标签：{}\n", item.tags.join("、"))); }
                    if let Some(url) = &item.source_url { out.push_str(&format!("来源：{} {}\n", item.source, url)); }
                    out.push('\n');
                }
            }
            Ok(out)
        }
    }
}
