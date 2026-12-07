//! 偏好应用域（离线）：ResolveOutcome、resolve 主流程、weighted_sample、
//! applied_json / preference_aware_fingerprint、offline_preference_select 与选择器应用
//! （whitelist/exclude/weight 链）。2026-12-07 自 offline/prefs.rs 拆出（规则 22：单文件 ≤800 行）。

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::prefs::{chain_for, LoadedPref, PreferenceRow, PreferenceSettings};
use super::{build_groups, catalog_fingerprint_of_pools, uniform_take, ALGORITHM, ALGORITHM_WEIGHTED, JavaRandom, OfflineCategory, OfflineDraw, OfflineError, Sha256, offline_uniform_select};
use crate::{AppliedPreference, Material};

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

pub(crate) fn f64_min(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

pub(crate) fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

/// createdAt 规范化为定宽可比较形态（服务端 `LocalDateTime` 时序比较的字符串近似）：
/// `YYYY-MM-DDTHH:MM[:SS]` → `YYYY-MM-DDTHH:MM:SS`（缺省部分补零）；
/// 非标准形态（带小数/偏移/非数字）原样返回，排序退化为字典序（仅影响极端脏数据）。
pub(crate) fn normalize_created_at(value: Option<&str>) -> String {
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
    use super::super::prefs::{global_enabled_default, parse_preference, PreferenceSelector, PreferenceTagRule, PreferenceParams};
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
    
}
