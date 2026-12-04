//! 离线偏好抽卡内核（CLI S4）：服务端 V9 偏好链（白名单/排除/权重）+ 指数键加权抽样
//! + 偏好感知指纹的 Rust 移植，与 `MusePreferenceResolver` / `MuseService.weightedSample` /
//! `MuseService.preferenceAwareFingerprint` 逐字节对齐（oracle 守护见
//! `evals/preference-draw-vectors.json`）。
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
        .filter(|row| row.enabled && (row.purpose_id == "*" || &row.purpose_id == purpose_id))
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

/// 偏好池变换结果（服务端 `MusePreferenceResolver.Outcome` 对应）。
#[derive(Debug, Clone, PartialEq)]
pub struct ResolveOutcome {
    /// 变换后的生效池（保持输入池顺序 = ID 字典序）。
    pub pool: Vec<Material>,
    /// 是否走加权路径（全部权重相等回落均匀时为 false）。
    pub weighted: bool,
    /// 权重表（weighted=false 时为 None）；与 pool 逐位对应。
    pub weights: Option<Vec<f64>>,
    /// 生效记录（应用序：白名单 ignored→applied → 排除 → 权重）。
    pub applied: Vec<AppliedPreference>,
    /// 收集到的 warning（fallback.warn 开关控制）。
    pub warnings: Vec<String>,
    /// 白名单是否生效（生效时服务端禁生成回退；离线本无回退）。
    pub whitelist_applied: bool,
}

/// 偏好池变换四阶段（服务端 `MusePreferenceResolver.resolve` 移植；离线不传生成回退）。
///
/// `base_pool` 须已按词条 ID 排序（调用方保证，与服务端 draw 循环一致）。
pub fn resolve(
    category_id: &str,
    base_pool: &[Material],
    chain: &[LoadedPref],
    count: usize,
    settings: &PreferenceSettings,
) -> Result<ResolveOutcome, OfflineError> {
    let mut pool: Vec<Material> = base_pool.to_vec();
    let mut applied: Vec<AppliedPreference> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // 阶段一：白名单决定 membership（intersect 组先取交，再与 union 组求并；权重不能复活被筛除词条）。
    let mut whitelist_applied = false;
    let whitelists = by_mode(chain, "whitelist");
    if !whitelists.is_empty() {
        let mut active: Vec<LoadedPref> = whitelists.clone();
        let mut filtered;
        loop {
            filtered = apply_whitelist(&pool, &active);
            if filtered.len() >= count || active.is_empty() {
                break;
            }
            let non_strict: Vec<usize> = active
                .iter()
                .enumerate()
                .filter(|(_, pref)| !pref.strict)
                .map(|(index, _)| index)
                .collect();
            if non_strict.is_empty() {
                return Err(OfflineError::WhitelistTooSmall {
                    filtered: filtered.len(),
                    count,
                    names: names_of(&active),
                });
            }
            for index in non_strict.iter().rev() {
                let dropped = active.remove(*index);
                applied.push(AppliedPreference {
                    id: dropped.id.clone(),
                    name: dropped.name.clone(),
                    mode: dropped.mode.clone(),
                    scope: dropped.scope.clone(),
                    category: category_id.to_string(),
                    effect: "ignored".to_string(),
                    matched_count: 0,
                });
                if settings.warn_on_fallback {
                    warnings.push(format!("偏好「{}」因池不足已忽略（strict=false）", dropped.name));
                }
            }
        }
        if !active.is_empty() {
            pool = filtered;
            whitelist_applied = true;
            for member in &active {
                applied.push(AppliedPreference {
                    id: member.id.clone(),
                    name: member.name.clone(),
                    mode: member.mode.clone(),
                    scope: member.scope.clone(),
                    category: category_id.to_string(),
                    effect: "applied".to_string(),
                    matched_count: hit_ids(member, &pool).len() as u32,
                });
            }
        }
    }

    // 阶段二：生成回退沿用既有行为；白名单生效时禁用。离线无生成能力 ⇒ 不传钩子（跳过）。

    // 阶段三：排除——命中即出池；池不足按 strict 语义处理。
    for exclude in by_mode(chain, "exclude") {
        let hits = hit_ids(&exclude, &pool);
        if hits.is_empty() {
            applied.push(record(&exclude, category_id, "no-op", 0));
            continue;
        }
        let reduced: Vec<Material> = pool
            .iter()
            .filter(|item| !hits.contains(&item.id))
            .cloned()
            .collect();
        if reduced.len() >= count {
            pool = reduced;
            applied.push(record(&exclude, category_id, "applied", hits.len() as u32));
        } else if exclude.strict {
            return Err(OfflineError::ExcludeTooSmall {
                name: exclude.name.clone(),
                removed: hits.len(),
                left: reduced.len(),
                count,
            });
        } else {
            applied.push(record(&exclude, category_id, "ignored", hits.len() as u32));
            if settings.warn_on_fallback {
                warnings.push(format!("偏好「{}」因池不足已忽略（strict=false）", exclude.name));
            }
        }
    }

    // 阶段四：权重叠乘后按 [weight.min, min(cap 链, weight.max)] 钳制；全部相等回落均匀快路径。
    let mut weighted = false;
    let mut weights: Option<Vec<f64>> = None;
    let weight_prefs = by_mode(chain, "weight");
    if !weight_prefs.is_empty() && pool.len() > 1 {
        let mut table = vec![1.0f64; pool.len()];
        let mut cap_all = settings.weight_max;
        for pref in &weight_prefs {
            let hits = hit_ids(pref, &pool);
            for (index, item) in pool.iter().enumerate() {
                table[index] *= if hits.contains(&item.id) { pref.boost } else { pref.decay };
            }
            cap_all = f64_min(cap_all, pref.cap);
            let differs = pref.boost != 1.0 || pref.decay != 1.0;
            applied.push(record(
                pref,
                category_id,
                if differs { "applied" } else { "no-op" },
                hits.len() as u32,
            ));
        }
        // 先钳制全部（含表头），再与已钳制的 table[0] 比较——服务端同序
        // （Java 循环内 weights[index] 钳制后即与已钳制的 weights[0] 比对）；钳制可能改变量纲，
        // 用钳制前的基准比较会把「钳后全等」误判为加权（vector #8 实测漂移）。
        let mut all_equal = true;
        let ceiling = f64_min(cap_all, settings.weight_max);
        for value in table.iter_mut() {
            *value = clamp(*value, settings.weight_min, ceiling);
        }
        let first = table[0];
        for value in table.iter() {
            if *value != first {
                all_equal = false;
                break;
            }
        }
        weighted = !all_equal;
        if !weighted {
            weights = None;
        } else {
            weights = Some(table);
        }
    } else if !weight_prefs.is_empty() {
        // 单条候选池无须权重；照常登记生效记录。
        for pref in &weight_prefs {
            applied.push(record(pref, category_id, "no-op", 0));
        }
    }

    Ok(ResolveOutcome {
        pool,
        weighted,
        weights,
        applied,
        warnings,
        whitelist_applied,
    })
}

/// 指数键无放回加权抽样（服务端 `weightedSample` 移植）：k(e) = -ln(u)/w(e)，
/// k 升序取前 count；并列按词条 ID 字典序。每件消耗一次 `nextDouble`（共享同一定性随机流）。
pub fn weighted_sample(
    pool: &[Material],
    weights: &[f64],
    count: usize,
    random: &mut JavaRandom,
) -> Vec<Material> {
    let mut keyed: Vec<(f64, &str, usize)> = pool
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut u = random.next_double();
            if u <= 0.0 {
                u = f64::MIN_POSITIVE; // nextDouble ∈ [0,1)；防御性避免 -ln(0)（服务端同款处理）
            }
            (-u.ln() / weights[index], item.id.as_str(), index)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    keyed.into_iter().take(count).map(|(_, _, index)| pool[index].clone()).collect()
}

/// Jackson 字符串转义（默认配置）：仅 `"`、`\` 与控制字符；非 ASCII 原样输出（不转义）。
fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 生效偏好摘要 JSON（服务端 `writeValueAsString(appliedMap 列表)` 逐字节一致）：
/// 键序 id,name,mode,scope,category,effect,matchedCount；元素逗号分隔无空白。
pub fn applied_json(applied: &[AppliedPreference]) -> String {
    let items: Vec<String> = applied
        .iter()
        .map(|item| {
            format!(
                "{{\"id\":{},\"name\":{},\"mode\":{},\"scope\":{},\"category\":{},\"effect\":{},\"matchedCount\":{}}}",
                json_escape(&item.id),
                json_escape(&item.name),
                json_escape(&item.mode),
                json_escape(&item.scope),
                json_escape(&item.category),
                json_escape(&item.effect),
                item.matched_count
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// 加权路径指纹（服务端 `preferenceAwareFingerprint` 移植）：
/// SHA-256(catalogFingerprint 十六进制串 + 0x1F + 生效偏好摘要 JSON)。
pub fn preference_aware_fingerprint(catalog_fingerprint: &str, applied: &[AppliedPreference]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(catalog_fingerprint.as_bytes());
    hasher.update(&[0x1F]);
    hasher.update(applied_json(applied).as_bytes());
    super::to_lower_hex(hasher.finish())
}

/// 离线偏好抽卡（S4）：本地池快照 + 已解析偏好链 → 四阶段变换 → 加权/均匀选择 → 指纹。
///
/// - 分类顺序 = 传入顺序；随机流按分类顺序逐类消费（与服务端同一约定）；
/// - 池不足（变换后仍不足 count）报 [`OfflineError::PoolTooSmall`]（与服务端 400 同文案；
///   离线无生成回退，调用方应提示）；
/// - 白名单/排除 strict 不满足报 [`OfflineError::WhitelistTooSmall`] / [`OfflineError::ExcludeTooSmall`]。
pub fn offline_preference_select(
    categories: &[OfflineCategory],
    prefs: &[LoadedPref],
    settings: &PreferenceSettings,
    seed: i64,
    count: usize,
) -> Result<OfflineDraw, OfflineError> {
    if count == 0 {
        return Err(OfflineError::InvalidCount);
    }
    let mut random = JavaRandom::new(seed);
    let mut selected: Vec<(String, Vec<Material>)> = Vec::with_capacity(categories.len());
    // 指纹输入 = 每分类变换后的生效池（服务端 pools.put 快照，按分类顺序）。
    let mut pools: Vec<(String, Vec<Material>)> = Vec::with_capacity(categories.len());
    let mut applied_all: Vec<AppliedPreference> = Vec::new();
    let mut any_weighted = false;
    for category in categories {
        let mut pool = category.pool.clone();
        pool.sort_by(|a, b| a.id.cmp(&b.id));
        let chain = chain_for(prefs, &category.id);
        let outcome = resolve(&category.id, &pool, &chain, count, settings)?;
        // 池不足校验先于指纹输入登记（服务端同一位置；离线无生成回退可填池）。
        if outcome.pool.len() < count {
            return Err(OfflineError::PoolTooSmall {
                label: category.label.clone(),
                size: outcome.pool.len(),
                count,
            });
        }
        pools.push((category.id.clone(), outcome.pool.clone()));
        let taken = if outcome.weighted {
            any_weighted = true;
            let weights = outcome.weights.as_deref().unwrap_or(&[]);
            weighted_sample(&outcome.pool, weights, count, &mut random)
        } else {
            let mut effective = outcome.pool.clone();
            uniform_take(&mut effective, &mut random, count)
        };
        selected.push((category.id.clone(), taken));
        applied_all.extend(outcome.applied);
    }
    let catalog = catalog_fingerprint_of_pools(&pools);
    let fingerprint = if any_weighted {
        preference_aware_fingerprint(&catalog, &applied_all)
    } else {
        catalog
    };
    Ok(OfflineDraw {
        groups: build_groups(&selected),
        fingerprint,
        algorithm: if any_weighted {
            ALGORITHM_WEIGHTED.to_string()
        } else {
            ALGORITHM.to_string()
        },
        applied: applied_all,
        selected,
    })
}

// ---- 内部辅助（与服务端同名私有方法对应） ----

fn record(pref: &LoadedPref, category_id: &str, effect: &str, matched: u32) -> AppliedPreference {
    AppliedPreference {
        id: pref.id.clone(),
        name: pref.name.clone(),
        mode: pref.mode.clone(),
        scope: pref.scope.clone(),
        category: category_id.to_string(),
        effect: effect.to_string(),
        matched_count: matched,
    }
}

fn by_mode(chain: &[LoadedPref], mode: &str) -> Vec<LoadedPref> {
    chain.iter().filter(|pref| pref.mode == mode).cloned().collect()
}

/// selector 命中集合：entryIds 命中或含任一 include 标签，且不含任一 exclude 标签（排除优先）。
fn hit_ids(pref: &LoadedPref, pool: &[Material]) -> HashSet<String> {
    pool.iter()
        .filter(|item| matches_selector(pref, item))
        .map(|item| item.id.clone())
        .collect()
}

fn matches_selector(pref: &LoadedPref, item: &Material) -> bool {
    if !pref.tag_exclude.is_empty() && contains_any(&item.tags, &pref.tag_exclude) {
        return false;
    }
    if pref.entry_ids.iter().any(|id| id == &item.id) {
        return true;
    }
    !pref.tag_include.is_empty() && contains_any(&item.tags, &pref.tag_include)
}

/// 素材标签以逗号拼接（服务端 DB 原始串口径）；命中判定按完整标签等值比较，不做子串匹配。
fn contains_any(item_tags: &[String], candidates: &[String]) -> bool {
    if candidates.is_empty() {
        return false;
    }
    let joined = item_tags.join(",");
    if joined.trim().is_empty() {
        return false;
    }
    let own: HashSet<&str> = joined.split(',').map(str::trim).filter(|tag| !tag.is_empty()).collect();
    candidates.iter().any(|candidate| own.contains(candidate.as_str()))
}

/// 白名单 membership：intersect 组依次取交（缺省语义），再与 union 组求并；无 intersect 组时 union 组自成集合。
fn apply_whitelist(pool: &[Material], active: &[LoadedPref]) -> Vec<Material> {
    let mut membership: Option<HashSet<String>> = None;
    let mut union_set: Option<HashSet<String>> = None;
    for pref in active {
        let hits = hit_ids(pref, pool);
        if pref.union {
            match &mut union_set {
                Some(set) => set.extend(hits),
                None => union_set = Some(hits),
            }
        } else {
            match &mut membership {
                Some(set) => set.retain(|id| hits.contains(id)),
                None => membership = Some(hits),
            }
        }
    }
    let allowed = match (membership, union_set) {
        (None, union) => union,
        (Some(mut set), union) => {
            if let Some(union) = union {
                set.extend(union);
            }
            Some(set)
        }
    };
    let Some(allowed) = allowed else {
        return Vec::new();
    };
    pool.iter().filter(|item| allowed.contains(&item.id)).cloned().collect()
}

fn names_of(prefs: &[LoadedPref]) -> String {
    let mut out = String::new();
    for pref in prefs {
        if !out.is_empty() {
            out.push('、');
        }
        out.push('「');
        out.push_str(&pref.name);
        out.push('」');
    }
    out
}

fn f64_min(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

/// createdAt 规范化为定宽可比较形态（服务端 `LocalDateTime` 时序比较的字符串近似）：
/// `YYYY-MM-DDTHH:MM[:SS]` → `YYYY-MM-DDTHH:MM:SS`（缺省部分补零）；
/// 非标准形态（带小数/偏移/非数字）原样返回，排序退化为字典序（仅影响极端脏数据）。
fn normalize_created_at(value: Option<&str>) -> String {
    let Some(text) = value else {
        return String::new();
    };
    let Some((date, time)) = text.split_once('T') else {
        return text.to_string();
    };
    let parts: Vec<&str> = time.split(':').collect();
    let (hour, minute, second) = match parts.len() {
        3 => (parts[0], parts[1], parts[2]),
        2 => (parts[0], parts[1], "00"),
        1 => (parts[0], "00", "00"),
        _ => return text.to_string(),
    };
    let numeric = |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    if !numeric(hour) || !numeric(minute) || !numeric(second) {
        return text.to_string();
    }
    format!("{date}T{hour}:{minute}:{second}")
}

#[cfg(test)]
mod tests {
    use super::*;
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
            slot_name: None,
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
    fn whitelist_intersect_and_union_define_membership() {
        let pool = vec![
            material("m0000", &["a", "b"]),
            material("m0001", &["a"]),
            material("m0002", &["b"]),
            material("m0003", &["c"]),
        ];
        let mut include_a = base_pref("wa", "whitelist", "global");
        include_a.tag_include = vec!["a".to_string()];
        let mut include_b = base_pref("wb", "whitelist", "global");
        include_b.tag_include = vec!["b".to_string()];
        // intersect（缺省）：a ∩ b = {m0000}，不足 count=2 → 两个 strict 白名单 → 显式失败。
        let error = resolve("character", &pool, &[include_a.clone(), include_b.clone()], 2, &settings())
            .expect_err("交集不足须显式失败");
        assert!(matches!(error, OfflineError::WhitelistTooSmall { filtered: 1, .. }));
        // union：a ∪ b = {m0000, m0001, m0002}，满足 count=2。
        include_b.union = true;
        let outcome = resolve("character", &pool, &[include_a.clone(), include_b.clone()], 2, &settings())
            .expect("并集应成功");
        assert!(outcome.whitelist_applied);
        let ids: Vec<&str> = outcome.pool.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["m0000", "m0001", "m0002"]);
        // 生效记录：两条白名单均 applied，matchedCount 以过滤后池计。
        assert_eq!(outcome.applied.len(), 2);
        assert!(outcome.applied.iter().all(|item| item.effect == "applied"));
    }

    #[test]
    fn non_strict_whitelist_drops_then_ignored_recorded() {
        let pool = vec![material("m0000", &["a"]), material("m0001", &["z"])];
        let mut include_z = base_pref("wz", "whitelist", "global");
        include_z.tag_include = vec!["z".to_string()]; // 命中 1 条 < count=2
        include_z.strict = false;
        let outcome = resolve("character", &pool, &[include_z], 2, &settings()).expect("非 strict 应可降级");
        assert!(!outcome.whitelist_applied, "全部丢弃 ⇒ 未生效");
        assert_eq!(outcome.pool.len(), 2, "回退全池");
        assert_eq!(outcome.applied[0].effect, "ignored");
        assert_eq!(outcome.warnings.len(), 1, "fallback.warn=1 记 warning");
    }

    #[test]
    fn exclude_removes_hits_and_strict_failure_mirrors_server() {
        let pool = vec![material("m0000", &["x"]), material("m0001", &["y"]), material("m0002", &["z"])];
        let mut exclude_x = base_pref("ex", "exclude", "global");
        exclude_x.tag_include = vec!["x".to_string()];
        let outcome = resolve("character", &pool, &[exclude_x.clone()], 2, &settings()).expect("排除一条仍够");
        assert_eq!(outcome.pool.len(), 2);
        assert_eq!(outcome.applied[0].effect, "applied");
        assert_eq!(outcome.applied[0].matched_count, 1);
        // 排除全部（strict）→ 显式失败（服务端同文案）。
        let mut exclude_all = base_pref("exall", "exclude", "global");
        exclude_all.tag_include = vec!["x".to_string(), "y".to_string(), "z".to_string()];
        let error = resolve("character", &pool, &[exclude_all], 1, &settings()).expect_err("排除全部须失败");
        match error {
            OfflineError::ExcludeTooSmall { name, removed, left, count } => {
                assert_eq!(name, "偏好-exall");
                assert_eq!((removed, left, count), (3, 0, 1));
            }
            other => panic!("错误类型不符：{other:?}"),
        }
    }

    #[test]
    fn weight_multiplies_clamps_and_falls_back_when_all_equal() {
        let pool = vec![
            material("m0000", &["hot"]),
            material("m0001", &[]),
            material("m0002", &[]),
        ];
        let mut boost = base_pref("w1", "weight", "global");
        boost.tag_include = vec!["hot".to_string()];
        boost.boost = 3.0;
        boost.decay = 0.5;
        boost.cap = 2.0;
        let outcome = resolve("character", &pool, &[boost.clone()], 2, &settings()).expect("加权成功");
        assert!(outcome.weighted, "权重有区分度 ⇒ 加权");
        let weights = outcome.weights.expect("权重表");
        // m0000: 3.0（未及 cap=2 的钳制？cap 钳制上限=min(cap=2, weight.max=10)=2 ⇒ 2.0）
        assert_eq!(weights, vec![2.0, 0.5, 0.5]);
        // boost=decay=1 ⇒ 全相等 ⇒ 回落均匀（零退化）。
        let flat = base_pref("w2", "weight", "global");
        let outcome = resolve("character", &pool, &[flat], 2, &settings()).expect("无区分度权重应回落");
        assert!(!outcome.weighted);
        assert!(outcome.weights.is_none());
        assert_eq!(outcome.applied[0].effect, "no-op");
        // 单条池无须权重。
        let single = vec![material("m0000", &["hot"])];
        let outcome = resolve("character", &single, &[boost], 1, &settings()).expect("单条池");
        assert!(!outcome.weighted);
        assert_eq!(outcome.applied[0].effect, "no-op");
    }

    #[test]
    fn weight_falls_back_when_clamp_makes_all_equal() {
        // 回归（oracle vector #8 实测漂移）：全部词条命中 ⇒ 叠乘后同值超 cap ⇒ 钳制到 cap 后全等
        // ⇒ 必须回落均匀。全等判定必须在钳制之后（服务端同序）。
        let pool = vec![
            material("m0000", &["hot"]),
            material("m0001", &["hot"]),
            material("m0002", &["hot"]),
        ];
        let mut capped = base_pref("w-cap", "weight", "global");
        capped.tag_include = vec!["hot".to_string()];
        capped.boost = 3.0;
        capped.decay = 0.5;
        capped.cap = 2.0;
        let outcome = resolve("character", &pool, &[capped], 2, &settings()).expect("钳制回落");
        assert!(!outcome.weighted, "钳制后全等 ⇒ 回落均匀");
        assert!(outcome.weights.is_none());
        assert_eq!(outcome.applied[0].effect, "applied", "偏好本身有区分度，记录仍为 applied");
    }

    #[test]
    fn applied_json_matches_jackson_shape() {
        let applied = vec![AppliedPreference {
            id: "p1".to_string(),
            name: "权重偏好「甲」".to_string(),
            mode: "weight".to_string(),
            scope: "category".to_string(),
            category: "character".to_string(),
            effect: "applied".to_string(),
            matched_count: 3,
        }];
        assert_eq!(
            applied_json(&applied),
            "[{\"id\":\"p1\",\"name\":\"权重偏好「甲」\",\"mode\":\"weight\",\"scope\":\"category\",\"category\":\"character\",\"effect\":\"applied\",\"matchedCount\":3}]"
        );
        assert_eq!(applied_json(&[]), "[]");
        // 引号/反斜杠/控制字符按 Jackson 默认转义；非 ASCII 不转义。
        let escaped = vec![AppliedPreference {
            id: "a\"b\\c".to_string(),
            name: "line\nbreak".to_string(),
            mode: "m".to_string(),
            scope: "s".to_string(),
            category: "c".to_string(),
            effect: "e".to_string(),
            matched_count: 1,
        }];
        assert_eq!(
            applied_json(&escaped),
            "[{\"id\":\"a\\\"b\\\\c\",\"name\":\"line\\nbreak\",\"mode\":\"m\",\"scope\":\"s\",\"category\":\"c\",\"effect\":\"e\",\"matchedCount\":1}]"
        );
    }

    #[test]
    fn preference_aware_fingerprint_mixes_catalog_and_applied() {
        let catalog = "abc";
        let applied = vec![AppliedPreference {
            id: "p1".to_string(),
            name: "n".to_string(),
            mode: "weight".to_string(),
            scope: "global".to_string(),
            category: "character".to_string(),
            effect: "applied".to_string(),
            matched_count: 2,
        }];
        let first = preference_aware_fingerprint(catalog, &applied);
        // 与手工 SHA-256(catalog || 0x1F || json) 对拍（黄金向量在 oracle 回放守护）。
        let mut hasher = Sha256::new();
        hasher.update(catalog.as_bytes());
        hasher.update(&[0x1F]);
        hasher.update(applied_json(&applied).as_bytes());
        assert_eq!(first, super::super::to_lower_hex(hasher.finish()));
        assert_eq!(first.len(), 64);
        // applied 变化 ⇒ 指纹变化。
        let mut changed = applied.clone();
        changed[0].matched_count = 3;
        assert_ne!(first, preference_aware_fingerprint(catalog, &changed));
    }

    #[test]
    fn offline_preference_select_is_deterministic_and_flags_weighted() {
        let categories = vec![OfflineCategory {
            id: "character".to_string(),
            label: "人物".to_string(),
            pool: pool(8),
        }];
        let mut boost = base_pref("w1", "weight", "global");
        boost.entry_ids = vec!["m0001".to_string(), "m0003".to_string()];
        boost.boost = 4.0;
        boost.decay = 0.2;
        let prefs = vec![parse_preference(&row(&boost), &settings())];
        let first = offline_preference_select(&categories, &prefs, &settings(), 20261204, 3)
            .expect("加权抽卡");
        assert_eq!(first.algorithm, ALGORITHM_WEIGHTED);
        assert_eq!(first.applied.len(), 1);
        let second = offline_preference_select(&categories, &prefs, &settings(), 20261204, 3)
            .expect("复现");
        assert_eq!(first.groups, second.groups, "同参可复现");
        assert_eq!(first.fingerprint, second.fingerprint);
        // 无偏好 ⇒ 均匀路径（算法标识回落，且与 offline_uniform_select 同指纹输入）。
        let flat = offline_preference_select(&categories, &[], &settings(), 20261204, 3)
            .expect("空链均匀抽卡");
        assert_eq!(flat.algorithm, ALGORITHM);
        assert!(flat.applied.is_empty());
        // 异 seed 敏感。
        assert_ne!(
            first.groups,
            offline_preference_select(&categories, &prefs, &settings(), 20261205, 3)
                .expect("异 seed")
                .groups
        );
    }

    #[test]
    fn offline_preference_select_pool_too_small_after_filter() {
        let categories = vec![OfflineCategory {
            id: "character".to_string(),
            label: "人物".to_string(),
            pool: pool(3),
        }];
        let mut whitelist = base_pref("w1", "whitelist", "global");
        whitelist.entry_ids = vec!["m0000".to_string()];
        whitelist.strict = true;
        let prefs = vec![parse_preference(&row(&whitelist), &settings())];
        // strict 白名单命中不足 count ⇒ 解析阶段即失败（服务端同序：resolve 先于池量校验）。
        assert_eq!(
            offline_preference_select(&categories, &prefs, &settings(), 7, 2),
            Err(OfflineError::WhitelistTooSmall {
                filtered: 1,
                count: 2,
                names: "「偏好-w1」".to_string()
            })
        );
        // 非 strict 白名单被丢弃 ⇒ 回落全池 3 件，满足 count=2。
        let mut loose = whitelist.clone();
        loose.strict = false;
        let loose_prefs = vec![parse_preference(&row(&loose), &settings())];
        let draw = offline_preference_select(&categories, &loose_prefs, &settings(), 7, 2)
            .expect("非 strict 白名单应回落全池");
        assert_eq!(draw.selected[0].1.len(), 2);
    }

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