use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::HashSet;

/// 离线抽卡内核（CLI S3）：java-random-v1 均匀路径的服务端等价实现与 oracle 向量守护。
pub mod offline;

/// 服务健康检查（契约 HealthEnvelope.data）：CLI/UI/脚本统一探测入口。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: String,
    pub service: String,
}

/// 分类与业务配置全部来自服务端 /api/muse/bootstrap（数据库 muse_category / muse_setting /
/// muse_category_field），客户端不再持有固定分类常量、标签映射、档案字段清单和业务上限。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub categories: Vec<Category>,
    /// 分类档案字段定义（V11）：展示标题数据化，客户端按下发定义渲染。
    #[serde(default)]
    pub category_fields: Vec<CategoryField>,
    pub settings: HashMap<String, i64>,
    /// 标签维度字典（V13）：维度名 → 该维度标签数；含档案维度与交叉维度，客户端据此做维度分组与提示。
    #[serde(default)]
    pub tag_dimensions: HashMap<String, u32>,
}

/// 分类档案字段定义行：categoryId 为 fiction-default / real-default 时是未知分类的回退哨行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryField {
    pub category_id: String,
    pub field_key: String,
    pub label: String,
    pub field_type: String,
    pub sort_order: u32,
    #[serde(default)]
    pub required: bool,
}

/// 结构化标签（V11）：跨所有者的结构定义；MERGED 时 merged_into 指向存活标签，筛选读时归一。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub status: String,
    pub merged_into: Option<String>,
    /// 维度归属（V13）：档案维度名或交叉维度名（如「主题」）；'' 表示未归维；字典由 bootstrap 下发。
    #[serde(default)]
    pub dimension: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// 标签创建/改名入参（V11）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagInput {
    pub name: String,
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
    pub fn is_fiction(&self) -> bool {
        self.content_kind == "fiction"
    }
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
    /// 词条状态（V12）：ENABLED=可参与抽卡池，DISABLED=停用；旧记录无此字段反序列化为 ENABLED。
    #[serde(default = "default_enabled_status")]
    pub status: String,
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
    /// 组合通道（V13/P2）响应装饰：该词条所属组合槽位名；仅组合抽卡结果填充，非数据列。
    #[serde(default)]
    pub slot_name: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// 词条状态缺省值：旧记录（无 status 字段）按启用处理。
fn default_enabled_status() -> String {
    "ENABLED".to_string()
}

impl Material {
    /// 是否可参与抽卡池（V12）：DISABLED 停用词条不参与装载。
    pub fn is_enabled(&self) -> bool {
        self.status != "DISABLED"
    }
}

/// 词条管理分页页（V12）：items 当前页、total 全量命中数、page/size 生效分页回声。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialPage {
    pub items: Vec<Material>,
    pub total: u64,
    pub page: u32,
    pub size: u32,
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
    /// 标签筛选（V11）：多标签 AND 语义；空/缺省 = 不筛选；与 purpose_id 互斥。
    #[serde(default)]
    pub tags: Vec<String>,
    pub count: u32,
    pub format: OutputFormat,
    pub online: bool,
    pub query: Option<String>,
    pub seed: Option<i64>,
    /// 抽卡目的 ID；与 categories 二选一，提供后从该目的的词条组合抽取。
    #[serde(default)]
    pub purpose_id: Option<String>,
    /// 偏好收窄：None = 适用该目的（或全局 *）的全部启用偏好；Some(空) = 显式不带；Some(非空) = 仅生效列出的偏好。
    #[serde(default)]
    pub preference_ids: Option<Vec<String>>,
    /// 组合通道（V13/P2）：与 categories/purposeId/tags 互斥；提供后按组合槽位抽取（count 固定 1）。
    #[serde(default)]
    pub combo_id: Option<String>,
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
    /// 本次抽卡实际参与的偏好（分类槽位 × 全序展开）；无偏好时为空。
    #[serde(default)]
    pub applied_preferences: Vec<AppliedPreference>,
    /// 生效偏好快照（历史接口返回）；复现以快照为准。
    #[serde(default)]
    pub pref_snapshot: Option<serde_json::Value>,
    /// 组合通道（V13/P2）：本次抽卡所用组合 ID；legacy/目的通道为 None。
    #[serde(default)]
    pub combo_id: Option<String>,
    /// 组合快照（槽位定义全量，复现依据）；非组合通道为 None。
    #[serde(default)]
    pub combo_snapshot: Option<serde_json::Value>,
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

fn default_true() -> bool {
    true
}

/// 组合槽位入参（V13）：候选来源 entry_ids / category_id / tag_filter 至少一种非空（D7，服务端校验）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboSlotInput {
    pub name: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub tag_filter: Option<PreferenceTagRule>,
    #[serde(default)]
    pub entry_ids: Vec<String>,
    #[serde(default = "default_slot_count")]
    pub count: u32,
}

fn default_slot_count() -> u32 {
    1
}

/// 组合模板入参（V13）：slots 非空且 ≤ combo.slots.max；slot_index 由数组顺序决定。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboInput {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub slots: Vec<ComboSlotInput>,
}

/// 组合槽位（V13）：slot_index 为 0 起的抽取与展示顺序；候选来源三选一或组合。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboSlot {
    pub slot_index: u32,
    pub name: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub tag_filter: Option<PreferenceTagRule>,
    #[serde(default)]
    pub entry_ids: Vec<String>,
    #[serde(default = "default_slot_count")]
    pub count: u32,
}

/// 组合模板（V13）：owner 隔离，status = ENABLED/DISABLED；DISABLED 组合不可抽卡（P2 引擎落地）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Combo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_active")]
    pub status: String,
    #[serde(default)]
    pub slots: Vec<ComboSlot>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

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

fn default_active() -> String {
    "ACTIVE".to_string()
}

/// 抽卡偏好（V9）：池修饰规则 = 数据行；purpose_id='*' 表示跨目的全局偏好。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preference {
    pub id: String,
    pub purpose_id: String,
    pub name: String,
    pub scope: String,
    #[serde(default)]
    pub category: Option<String>,
    pub mode: String,
    pub selector: PreferenceSelector,
    #[serde(default)]
    pub params: PreferenceParams,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceInput {
    pub purpose_id: String,
    pub name: String,
    pub scope: String,
    #[serde(default)]
    pub category: Option<String>,
    pub mode: String,
    pub selector: PreferenceSelector,
    #[serde(default)]
    pub params: PreferenceParams,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub note: Option<String>,
}

/// 目标词条集合 = entryIds ∪ tagRule.include − tagRule.exclude；至少一项非空。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceSelector {
    #[serde(default)]
    pub entry_ids: Vec<String>,
    #[serde(default)]
    pub tag_rule: Option<PreferenceTagRule>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceTagRule {
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// 按 mode 取相关字段：whitelist=strict/combine；exclude=strict；weight=boost/decay/cap（倍率，1.0=不变）。
/// strict 仅在白名单/排除模式序列化（服务端拒绝 weight 模式携带 strict）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    #[serde(default)]
    pub combine: Option<String>,
    #[serde(default)]
    pub boost: Option<f64>,
    #[serde(default)]
    pub decay: Option<f64>,
    #[serde(default)]
    pub cap: Option<f64>,
}

/// 单条偏好在某分类槽位的参与记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedPreference {
    pub id: String,
    pub name: String,
    pub mode: String,
    pub scope: String,
    pub category: String,
    /// applied=已生效；ignored=池不足被丢弃；no-op=未产生区分度。
    pub effect: String,
    pub matched_count: u32,
}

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

/// 批量导入单条词条（V14）：业务字段与 MaterialInput 一致（另含可选 status），不含 id。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialImportItem {
    pub category: String,
    pub name: String,
    pub summary: String,
    #[serde(default)]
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
    #[serde(default)]
    pub current_status: Option<String>,
    /// 可选：DISABLED=导入后停用（退出抽卡池）；缺省或 ENABLED=启用；其余值该条失败。
    #[serde(default)]
    pub status: Option<String>,
}

impl MaterialImportItem {
    /// 转单条录入入参（去掉 status），供调用方复用 create_material 语义。
    pub fn to_input(&self) -> MaterialInput {
        MaterialInput {
            category: self.category.clone(),
            name: self.name.clone(),
            summary: self.summary.clone(),
            tags: self.tags.clone(),
            appearance: self.appearance.clone(),
            personality: self.personality.clone(),
            background: self.background.clone(),
            abilities: self.abilities.clone(),
            habits: self.habits.clone(),
            relations: self.relations.clone(),
            current_status: self.current_status.clone(),
        }
    }
}

/// 批量导入请求体（V14）：items 非空且数量 ≤ 设置 material.import.batch.max。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialImportPayload {
    pub items: Vec<MaterialImportItem>,
}

/// 单条导入失败记录（不阻断其余条目）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialImportError {
    /// 在 items 中的原始下标（从 0 起）。
    pub index: u32,
    /// 该条 trim 后的名称（可能为空）。
    pub name: String,
    pub reason: String,
}

/// 批量导入计数结果（V14）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialImportResult {
    pub total: u32,
    pub imported: u32,
    /// 同名（忽略大小写）跳过数，含批内重复与唯一键竞态兜底。
    pub skipped: u32,
    pub failed: u32,
    #[serde(default)]
    pub errors: Vec<MaterialImportError>,
}

/// 导出条目（V14）：id 仅存在于导出文件供审计，导入端忽略；业务字段与 MaterialImportItem 对齐。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialExportItem {
    pub id: String,
    pub category: String,
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub status: String,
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
    #[serde(default)]
    pub current_status: Option<String>,
}

impl MaterialExportItem {
    /// 转导入条目（丢弃 id），实现导出文件直接回灌。
    pub fn to_import_item(&self) -> MaterialImportItem {
        MaterialImportItem {
            category: self.category.clone(),
            name: self.name.clone(),
            summary: self.summary.clone(),
            tags: self.tags.clone(),
            appearance: self.appearance.clone(),
            personality: self.personality.clone(),
            background: self.background.clone(),
            abilities: self.abilities.clone(),
            habits: self.habits.clone(),
            relations: self.relations.clone(),
            current_status: self.current_status.clone(),
            status: Some(self.status.clone()),
        }
    }
}

/// 自定义素材导出文件（V14）：kind 为格式标识，导出文件可直接回灌（同名跳过 → 幂等）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialExport {
    pub kind: String,
    pub version: u32,
    pub exported_at: String,
    pub category: Option<String>,
    pub count: u32,
    pub items: Vec<MaterialExportItem>,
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
    /// 省略或空数组 = 全部分类（服务端语义，契约 OpenAPI RefreshRequest）。
    #[serde(default)]
    pub categories: Vec<String>,
    /// 检索词；长度上限为设置 online.query.max.length。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// 每分类最多补全条数；省略由服务端取默认（OpenAPI default: 20，上限 materials.refresh.limit.max）。
    /// 客户端不内置默认值：缺省即不下发，由服务端单点决定。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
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
/// 抽卡参数本地预校验（与服务端 `MuseService.draw` 同一校验链；服务端仍会复校）。
///
/// - 目的通道（`purpose` 有值）与分类直传互斥，双缺亦拒绝（服务端三处 400 口径）；
/// - 轮数区间上下界均来自 bootstrap 设置（`draw.count.min` / `draw.count.max`）；
/// - 分类直传通道才校验分类非空、条数上限与重复（目的通道的分类由目的词条推导）。
pub fn validate_draw(
    categories: &[String],
    purpose: Option<&str>,
    count: u32,
    min_count: u32,
    max_categories: u32,
    max_count: u32,
) -> Result<(), MuseError> {
    if purpose.is_some() && !categories.is_empty() {
        return Err(MuseError::Validation("抽卡目的与分类选择不能同时使用：请二选一".into()));
    }
    if purpose.is_none() {
        if categories.is_empty() {
            return Err(MuseError::Validation("请选择抽卡分类或指定抽卡目的".into()));
        }
        if categories.len() > max_categories as usize {
            return Err(MuseError::Validation(format!(
                "请选择 1～{max_categories} 个素材分类"
            )));
        }
    }
    if count < min_count || count > max_count {
        return Err(MuseError::Validation(format!(
            "组合数量必须在 {min_count}～{max_count} 之间"
        )));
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

pub fn render(
    groups: &[DrawGroup],
    format: OutputFormat,
    labels: &HashMap<String, String>,
) -> Result<String, MuseError> {
    match format {
        OutputFormat::Json => Ok(serde_json::to_string_pretty(
            &serde_json::json!({ "groups": groups }),
        )?),
        OutputFormat::Markdown => {
            let mut out = String::new();
            for group in groups {
                out.push_str(&format!("# 灵感组合 {}\n\n", group.index));
                for item in &group.items {
                    out.push_str(&format!(
                        "## {}\n**{}**\n\n{}\n\n",
                        label_of(labels, &item.category),
                        item.name,
                        item.summary
                    ));
                    if !item.tags.is_empty() {
                        out.push_str(&format!("- 标签：{}\n", item.tags.join("、")));
                    }
                    if let Some(url) = &item.source_url {
                        out.push_str(&format!("- 来源：[{}]({})\n", item.source, url));
                    }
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
                    out.push_str(&format!(
                        "[{}] {}\n{}\n",
                        label_of(labels, &item.category),
                        item.name,
                        item.summary
                    ));
                    if !item.tags.is_empty() {
                        out.push_str(&format!("标签：{}\n", item.tags.join("、")));
                    }
                    if let Some(url) = &item.source_url {
                        out.push_str(&format!("来源：{} {}\n", item.source, url));
                    }
                    out.push('\n');
                }
            }
            Ok(out)
        }
    }
}
