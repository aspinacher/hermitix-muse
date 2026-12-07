//! 离线偏好抽卡内核（CLI S4）：服务端 V9 偏好链（白名单/排除/权重）+ 指数键加权抽样
//! + 偏好感知指纹的 Rust 移植，与 `MusePreferenceResolver` / `MuseService.weightedSample` /
//!   `MuseService.preferenceAwareFingerprint` 逐字节对齐（oracle 守护见
//!   `evals/preference-draw-vectors.json`）。
//!
//! 移植口径（服务端 `MuseService.draw` 通道族）：
//! 1. 偏好装载：缺省 = 本次抽卡目的（legacy 通道即全局 `*`；目的通道 = 该目的桶 + 全局桶）
//!    的全部启用偏好；显式 ID 收窄（适用性按 `applicableTo` 本地镜像，不满足显式报错）；
//! 2. 链排序 `chainFor`：分类级 > 全局级；同级 priority 降序、createdAt 升序（时序）、id 字典序；
//! 3. 池变换四阶段：白名单定 membership（intersect 先交、再与 union 求并）→ 生成回退（离线无此能力，
//!    由调用方对池不足显式报错）→ 排除剔除 → 权重叠乘钳制；全部权重相等 ⇒ 回落均匀快路径（零退化）；
//! 4. 加权抽样：k(e) = -ln(u)/w(e)，k 升序取前 count，并列按词条 ID 字典序；
//! 5. 指纹：加权路径 = SHA-256（catalogFingerprint 十六进制串 + 0x1F + 生效偏好摘要 JSON）；
//!    摘要 JSON 与 Jackson `writeValueAsString` 逐字节一致（键序、无空白、非 ASCII 不转义）。
//!
//! 与服务端的已知语义差（离线无能力，调用方显式暴露）：
//! - 生成回退（`ensurePoolCapacity`）：联网/生成能力属服务端，离线池不足直接报错（exit 4 同语义）；
//! - 失效词条清理 warning：服务端按库存在性剔除并提示，离线仅凭快照匹配（悬空 ID 自然不命中）；
//! - `fallback.warn` 开关：离线保留开关语义（warning 收集），但无服务端 warning 聚合通道。

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use super::prefs_apply::{clamp, f64_min, normalize_created_at};
// 兼容旧路径（oracle_vectors 与历史引用）：应用域函数经 prefs_apply 实现，这里 re-export
pub use super::prefs_apply::{applied_json, offline_preference_select, preference_aware_fingerprint, resolve, weighted_sample, ResolveOutcome};

use super::{
    build_groups, catalog_fingerprint_of_pools, uniform_take, JavaRandom, Material, ALGORITHM,
    ALGORITHM_WEIGHTED, OfflineCategory, OfflineDraw, OfflineError, Sha256,
};
use crate::{AppliedPreference, Preference};

/// 权重钳制与回退开关（来自 bootstrap settings，数据驱动；单位与设置一致，解析时 /1000）。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceSettings {
    /// `preference.weight.min` / 1000（权重下限倍率）。
    pub weight_min: f64,
    /// `preference.weight.max` / 1000（权重上限倍率）。
    pub weight_max: f64,
    /// `preference.cap.max` / 1000（钳制上限倍率）。
    pub cap_max: f64,
    /// `preference.fallback.warn` == 1：偏好因池不足被忽略时写 warning。
    pub warn_on_fallback: bool,
}

impl PreferenceSettings {
    /// 从 bootstrap settings 构建；三个权重键缺失返回 None（调用方显式失败，不内置缺省）。
    pub fn from_settings(settings: &HashMap<String, i64>) -> Option<Self> {
        let weight_min = *settings.get("preference.weight.min")? as f64 / 1000.0;
        let weight_max = *settings.get("preference.weight.max")? as f64 / 1000.0;
        let cap_max = *settings.get("preference.cap.max")? as f64 / 1000.0;
        let warn_on_fallback = settings.get("preference.fallback.warn").copied().unwrap_or(0) == 1;
        Some(Self { weight_min, weight_max, cap_max, warn_on_fallback })
    }
}

/// 偏好行（`GET /api/muse/preferences` 返回形态；selector/params 为展开后的 JSON 对象）。
/// Serialize：CLI 缓存落盘（evals/oracle 回放仅用 Deserialize）。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceRow {
    pub id: String,
    pub purpose_id: String,
    pub name: String,
    pub scope: String,
    #[serde(default)]
    pub category: Option<String>,
    pub mode: String,
    #[serde(default)]
    pub selector: Option<PreferenceSelector>,
    #[serde(default)]
    pub params: Option<PreferenceParams>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceSelector {
    #[serde(default)]
    pub entry_ids: Option<Vec<String>>,
    #[serde(default)]
    pub tag_rule: Option<PreferenceTagRule>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PreferenceTagRule {
    #[serde(default)]
    pub include: Option<Vec<String>>,
    #[serde(default)]
    pub exclude: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PreferenceParams {
    #[serde(default)]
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

/// 契约 API 行 → 离线行（CLI bootstrap 缓存与离线装载复用；API 形态逐字段透传，
/// 空集合以 Some(空) 保持与 API JSON 一致——parse_preference 对空/缺省同解）。
impl From<&Preference> for PreferenceRow {
    fn from(pref: &Preference) -> Self {
        PreferenceRow {
            id: pref.id.clone(),
            purpose_id: pref.purpose_id.clone(),
            name: pref.name.clone(),
            scope: pref.scope.clone(),
            category: pref.category.clone(),
            mode: pref.mode.clone(),
            selector: Some(PreferenceSelector {
                entry_ids: Some(pref.selector.entry_ids.clone()),
                tag_rule: pref.selector.tag_rule.as_ref().map(|rule| PreferenceTagRule {
                    include: Some(rule.include.clone()),
                    exclude: Some(rule.exclude.clone()),
                }),
            }),
            params: Some(PreferenceParams {
                strict: pref.params.strict,
                combine: pref.params.combine.clone(),
                boost: pref.params.boost,
                decay: pref.params.decay,
                cap: pref.params.cap,
            }),
            enabled: pref.enabled,
            priority: pref.priority as i64,
            created_at: pref.created_at.clone(),
        }
    }
}

/// 已解析偏好（服务端 `MusePreferenceResolver.Loaded` 对应；selector/params 已展开、
/// 权重已按当前设置钳制；createdAt 已规范化为定宽可比较形态）。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPref {
    pub id: String,
    pub name: String,
    pub purpose_id: String,
    pub scope: String,
    pub category: Option<String>,
    pub mode: String,
    pub entry_ids: Vec<String>,
    pub tag_include: Vec<String>,
    pub tag_exclude: Vec<String>,
    pub strict: bool,
    pub union: bool,
    pub boost: f64,
    pub decay: f64,
    pub cap: f64,
    pub priority: i64,
    pub created_at: String,
}

/// 偏好装载默认集合（服务端 `listEnabledForDraw(owner, '*')` 等价）：启用 + 全局目的。
pub fn global_enabled_default(rows: &[PreferenceRow]) -> Vec<PreferenceRow> {
    rows.iter()
        .filter(|row| row.enabled && row.purpose_id == "*")
        .cloned()
        .collect()
}

/// 偏好装载默认集合（服务端 `listEnabledForDraw(owner, purposeId)` 等价，S5 目的通道）：
/// 启用 + 目的桶（该目的自身）或全局桶（服务端 SQL `purpose_id IN (purposeId, '*')`）。
pub fn purpose_enabled_default(rows: &[PreferenceRow], purpose_id: &str) -> Vec<PreferenceRow> {
    rows.iter()
        .filter(|row| row.enabled && (row.purpose_id == "*" || row.purpose_id == purpose_id))
        .cloned()
        .collect()
}

/// 偏好装载收窄（S5，CLI 离线通道单一真源；替代 CLI 私有实现）：
/// - 缺省（`requested` 空）：`purpose_id` 有值走目的桶+全局桶（服务端目的通道口径），
///   否则全局桶（legacy 通道口径，服务端 `drawPurpose = '*'`）；
/// - 显式 ID：须在缓存行内、启用且适用本次抽卡（服务端 `applicableTo`：
///   偏好 `purpose_id == '*'` 或等于本次 `purpose_id`；legacy 通道仅全局桶适用）；
/// - 不满足 → [`OfflineError::PreferenceNotApplicable`]（本地缓存口径，与服务端 400
///   「偏好不存在、已停用或不适用于本次抽卡」弱镜像：缓存刷新后同参可能成立，调用方显式分叉）。
pub fn narrow_preferences(
    rows: &[PreferenceRow],
    requested: &[String],
    purpose_id: Option<&str>,
) -> Result<Vec<PreferenceRow>, OfflineError> {
    if requested.is_empty() {
        return Ok(match purpose_id {
            Some(purpose) => purpose_enabled_default(rows, purpose),
            None => global_enabled_default(rows),
        });
    }
    let mut selected: Vec<PreferenceRow> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for id in requested {
        match rows.iter().find(|row| &row.id == id) {
            Some(row) if row.enabled && applicable_offline(row, purpose_id) => {
                selected.push(row.clone())
            }
            _ => missing.push(id.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(OfflineError::PreferenceNotApplicable { ids: missing.join(", ") });
    }
    Ok(selected)
}

/// 本地缓存口径的适用性（服务端 `applicableTo` 移植）：全局桶恒适用；
/// 目的桶偏好仅当本次抽卡走同一目的通道时适用（legacy 通道不适用）。
fn applicable_offline(row: &PreferenceRow, purpose_id: Option<&str>) -> bool {
    if row.purpose_id == "*" {
        return true;
    }
    purpose_id.is_some_and(|purpose| row.purpose_id == purpose)
}

/// 库行 → 解析定义（服务端 `parsePreference` 移植）：权重倍率按当前设置钳制；
/// strict 缺省 true；combine = "union" 记 union；悬空 entryIds 离线不剔除（自然不命中）。
pub fn parse_preference(row: &PreferenceRow, settings: &PreferenceSettings) -> LoadedPref {
    let entry_ids = row
        .selector
        .as_ref()
        .and_then(|selector| selector.entry_ids.clone())
        .unwrap_or_default();
    let tag_rule = row
        .selector
        .as_ref()
        .and_then(|selector| selector.tag_rule.clone());
    let tag_include = tag_rule.as_ref().and_then(|rule| rule.include.clone()).unwrap_or_default();
    let tag_exclude = tag_rule.as_ref().and_then(|rule| rule.exclude.clone()).unwrap_or_default();
    let params = row.params.clone().unwrap_or(PreferenceParams {
        strict: None,
        combine: None,
        boost: None,
        decay: None,
        cap: None,
    });
    let boost = clamp(params.boost.unwrap_or(1.0), 1.0, settings.weight_max);
    let decay = clamp(params.decay.unwrap_or(1.0), settings.weight_min, 1.0);
    let cap = clamp(
        params.cap.unwrap_or(settings.cap_max),
        settings.weight_min,
        f64_min(settings.cap_max, settings.weight_max),
    );
    LoadedPref {
        id: row.id.clone(),
        name: row.name.clone(),
        purpose_id: row.purpose_id.clone(),
        scope: row.scope.clone(),
        category: row.category.clone(),
        mode: row.mode.clone(),
        entry_ids,
        tag_include,
        tag_exclude,
        strict: params.strict.unwrap_or(true),
        union: params.combine.as_deref() == Some("union"),
        boost,
        decay,
        cap,
        priority: row.priority,
        created_at: normalize_created_at(row.created_at.as_deref()),
    }
}

/// 全序裁决（服务端 `chainFor` 移植）：分类级 > 全局级；同级 priority 降序、createdAt 升序、id 字典序。
pub fn chain_for(prefs: &[LoadedPref], category_id: &str) -> Vec<LoadedPref> {
    let mut chain: Vec<LoadedPref> = prefs
        .iter()
        .filter(|pref| pref.scope != "category" || pref.category.as_deref() == Some(category_id))
        .cloned()
        .collect();
    chain.sort_by(|a, b| {
        let rank = |pref: &LoadedPref| if pref.scope == "category" { 0 } else { 1 };
        rank(a)
            .cmp(&rank(b))
            .then(b.priority.cmp(&a.priority))
            .then(a.created_at.cmp(&b.created_at))
            .then(a.id.cmp(&b.id))
    });
    chain
}


#[cfg(test)]
mod tests {
    use super::*;
    use super::super::prefs_apply::normalize_created_at;
    use crate::Material;

    fn settings() -> PreferenceSettings {
        // 现网值：preference.weight.min=100 → 0.1；weight.max=10000 → 10.0；cap.max=100000 → 100.0
        PreferenceSettings {
            weight_min: 0.1,
            weight_max: 10.0,
            cap_max: 100.0,
            warn_on_fallback: true,
        }
    }

    fn material(id: &str, tags: &[&str]) -> Material {
        Material {
            id: id.to_string(),
            category: "character".to_string(),
            name: format!("name-{id}"),
            summary: format!("summary-{id}"),
            source: "seed".to_string(),
            source_url: None,
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            status: "ENABLED".to_string(),
            owner_user_id: None,
            seed_batch: None,
            appearance: None,
            personality: None,
            background: None,
            abilities: None,
            habits: None,
            relations: None,
            current_status: None,
            created_at: None,
            updated_at: Some("2026-01-01T00:00:01".to_string()),
        }
    }

    fn pool(size: usize) -> Vec<Material> {
        (0..size).map(|index| material(&format!("m{index:04}"), &[])).collect()
    }

    fn base_pref(id: &str, mode: &str, scope: &str) -> LoadedPref {
        LoadedPref {
            id: id.to_string(),
            name: format!("偏好-{id}"),
            purpose_id: "*".to_string(),
            scope: scope.to_string(),
            category: None,
            mode: mode.to_string(),
            entry_ids: Vec::new(),
            tag_include: Vec::new(),
            tag_exclude: Vec::new(),
            strict: true,
            union: false,
            boost: 1.0,
            decay: 1.0,
            cap: 100.0,
            priority: 0,
            created_at: "2026-01-01T00:00:00".to_string(),
        }
    }

    fn row(pref: &LoadedPref) -> PreferenceRow {
        PreferenceRow {
            id: pref.id.clone(),
            purpose_id: pref.purpose_id.clone(),
            name: pref.name.clone(),
            scope: pref.scope.clone(),
            category: pref.category.clone(),
            mode: pref.mode.clone(),
            selector: Some(PreferenceSelector {
                entry_ids: Some(pref.entry_ids.clone()),
                tag_rule: Some(PreferenceTagRule {
                    include: Some(pref.tag_include.clone()),
                    exclude: Some(pref.tag_exclude.clone()),
                }),
            }),
            params: Some(PreferenceParams {
                strict: Some(pref.strict),
                combine: Some(if pref.union { "union".to_string() } else { "intersect".to_string() }),
                boost: Some(pref.boost),
                decay: Some(pref.decay),
                cap: Some(pref.cap),
            }),
            enabled: true,
            priority: pref.priority,
            created_at: Some(pref.created_at.clone()),
        }
    }

    #[test]
    fn parse_clamps_weights_like_server() {
        let mut pref = base_pref("p1", "weight", "global");
        pref.boost = 99.0; // 超出 weight.max=10 → 钳 10
        pref.decay = 0.01; // 低于 weight.min=0.1 → 钳 0.1
        pref.cap = 999.0; // 超出 min(cap.max=100, weight.max=10) → 钳 10
        pref.strict = false;
        pref.union = true;
        let loaded = parse_preference(&row(&pref), &settings());
        assert_eq!(loaded.boost, 10.0);
        assert_eq!(loaded.decay, 0.1);
        assert_eq!(loaded.cap, 10.0);
        assert!(!loaded.strict, "strict=false 透传");
        assert!(loaded.union, "combine=union 记 union");
        // strict 缺省 → true（服务端 params.strict()==null || strict()）。
        let mut plain = row(&base_pref("p2", "exclude", "global"));
        plain.params.as_mut().unwrap().strict = None;
        assert!(parse_preference(&plain, &settings()).strict);
        // boost 缺省 1.0、cap 缺省 cap.max；cap 上限 = min(cap.max=100, weight.max=10) ⇒ 钳 10（服务端同式）。
        let bare = base_pref("p3", "weight", "global");
        let mut bare_row = row(&bare);
        bare_row.params.as_mut().unwrap().boost = None;
        bare_row.params.as_mut().unwrap().cap = None;
        let parsed = parse_preference(&bare_row, &settings());
        assert_eq!(parsed.boost, 1.0);
        assert_eq!(parsed.cap, 10.0);
    }

    #[test]
    fn chain_orders_category_before_global_then_priority_created_id() {
        let mut global = base_pref("g1", "weight", "global");
        global.priority = 5;
        let mut category = base_pref("c1", "weight", "category");
        category.category = Some("character".to_string());
        category.priority = 1;
        let mut category_low = base_pref("c0", "weight", "category");
        category_low.category = Some("character".to_string());
        category_low.priority = 1;
        category_low.created_at = "2025-12-31T23:59:59".to_string(); // 早于 c1
        let other_category = base_pref("cX", "weight", "category");
        let chain = chain_for(&[global, category, category_low.clone(), other_category], "character");
        let ids: Vec<&str> = chain.iter().map(|pref| pref.id.as_str()).collect();
        // 分类级优先（同 priority 时 created_at 早的在前：c0 < c1），全局随后；异分类被过滤。
        assert_eq!(ids, vec!["c0", "c1", "g1"]);
    }

    #[test]

    #[test]
    fn normalize_created_at_fills_missing_parts() {
        assert_eq!(normalize_created_at(Some("2026-01-01T09:15:30")), "2026-01-01T09:15:30");
        assert_eq!(normalize_created_at(Some("2026-01-01T09:15")), "2026-01-01T09:15:00");
        assert_eq!(normalize_created_at(Some("2026-01-01T09")), "2026-01-01T09:00:00");
        assert_eq!(normalize_created_at(None), "");
        // 非标准形态原样返回（避免猜测性改写）。
        assert_eq!(normalize_created_at(Some("2026-01-01T09:15:30.500")), "2026-01-01T09:15:30.500");
        assert_eq!(normalize_created_at(Some("2026-01-01")), "2026-01-01");
    }

    #[test]
    fn global_enabled_default_filters_enabled_and_global() {
        let global = row(&base_pref("g", "weight", "global"));
        let mut purpose = row(&base_pref("p", "weight", "global"));
        purpose.purpose_id = "purpose-1".to_string();
        let mut disabled = row(&base_pref("d", "weight", "global"));
        disabled.enabled = false;
        let selected = global_enabled_default(&[global, purpose, disabled]);
        let ids: Vec<&str> = selected.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["g"]);
    }

    #[test]
    fn preference_row_converts_from_contract_row() {
        use crate::Preference;
        let pref = Preference {
            id: "p-1".into(),
            purpose_id: "*".into(),
            name: "热度权重".into(),
            scope: "category".into(),
            category: Some("character".into()),
            mode: "weight".into(),
            selector: crate::PreferenceSelector {
                entry_ids: vec!["m-1".into()],
                tag_rule: Some(crate::PreferenceTagRule {
                    include: vec!["hot".into()],
                    exclude: vec!["cold".into()],
                }),
            },
            params: crate::PreferenceParams {
                strict: Some(false),
                combine: Some("union".into()),
                boost: Some(2.0),
                decay: Some(0.5),
                cap: Some(3.0),
            },
            enabled: true,
            priority: 7,
            note: None,
            created_at: Some("2026-01-01T00:00:00".into()),
            updated_at: None,
        };
        let converted: PreferenceRow = (&pref).into();
        let loaded = parse_preference(&converted, &settings());
        assert_eq!(loaded.id, "p-1");
        assert_eq!(loaded.purpose_id, "*");
        assert_eq!(loaded.scope, "category");
        assert_eq!(loaded.category.as_deref(), Some("character"));
        assert_eq!(loaded.entry_ids, vec!["m-1".to_string()]);
        assert_eq!(loaded.tag_include, vec!["hot".to_string()]);
        assert_eq!(loaded.tag_exclude, vec!["cold".to_string()]);
        assert!(!loaded.strict);
        assert!(loaded.union);
        assert_eq!(loaded.boost, 2.0);
        assert_eq!(loaded.decay, 0.5);
        assert_eq!(loaded.cap, 3.0);
        assert_eq!(loaded.priority, 7);
    }

    fn ids(rows: Vec<PreferenceRow>) -> Vec<String> {
        rows.into_iter().map(|row| row.id).collect()
    }

    #[test]
    fn narrow_preferences_default_scopes_like_server() {
        let mut global = base_pref("g1", "whitelist", "global");
        global.purpose_id = "*".to_string();
        let global_disabled = base_pref("g2", "exclude", "global");
        let mut purpose_pref = base_pref("p1", "weight", "global");
        purpose_pref.purpose_id = "purpose-1".to_string();
        let mut other_pref = base_pref("o1", "weight", "global");
        other_pref.purpose_id = "purpose-2".to_string();
        let rows = vec![
            row(&global),
            {
                let mut disabled = row(&global_disabled);
                disabled.enabled = false;
                disabled
            },
            row(&purpose_pref),
            row(&other_pref),
        ];
        // legacy 通道默认 = 仅启用全局桶（服务端 drawPurpose='*'）。
        assert_eq!(ids(narrow_preferences(&rows, &[], None).unwrap()), vec!["g1".to_string()]);
        // 目的通道默认 = 启用 +（该目的桶 or 全局桶）（服务端 purpose_id IN (purposeId, '*')）。
        assert_eq!(
            ids(narrow_preferences(&rows, &[], Some("purpose-1")).unwrap()),
            vec!["g1".to_string(), "p1".to_string()]
        );
    }

    #[test]
    fn narrow_preferences_explicit_ids_check_applicability() {
        let global = base_pref("g1", "whitelist", "global");
        let mut purpose_pref = base_pref("p1", "weight", "global");
        purpose_pref.purpose_id = "purpose-1".to_string();
        let rows = vec![
            row(&global),
            {
                let mut disabled = row(&base_pref("d1", "exclude", "global"));
                disabled.enabled = false;
                disabled
            },
            row(&purpose_pref),
        ];
        // 全局桶偏好对目的通道适用；目的桶偏好仅对同一目的通道适用。
        assert_eq!(
            ids(narrow_preferences(&rows, &["g1".to_string()], Some("purpose-1")).unwrap()),
            vec!["g1".to_string()]
        );
        assert_eq!(
            ids(narrow_preferences(&rows, &["p1".to_string()], Some("purpose-1")).unwrap()),
            vec!["p1".to_string()]
        );
        // 异目的 / legacy 通道适用目的桶偏好 / 停用 / 不存在 → 本地缓存口径报错（调用方 exit 2 分叉）。
        for (requested, purpose) in [
            (vec!["p1".to_string()], Some("purpose-2")),
            (vec!["p1".to_string()], None),
            (vec!["d1".to_string()], None),
            (vec!["nope".to_string()], Some("purpose-1")),
        ] {
            let error = narrow_preferences(&rows, &requested, purpose).unwrap_err();
            assert!(
                matches!(error, OfflineError::PreferenceNotApplicable { .. }),
                "{requested:?}/{purpose:?} 应报 PreferenceNotApplicable，实际 {error:?}"
            );
        }
    }
}