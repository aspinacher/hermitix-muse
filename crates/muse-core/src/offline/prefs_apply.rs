//! 偏好应用域（离线）：ResolveOutcome、resolve 主流程、weighted_sample、
//! applied_json / preference_aware_fingerprint、offline_preference_select 与选择器应用
//! （whitelist/exclude/weight 链）。2026-12-07 自 offline/prefs.rs 拆出（规则 22：单文件 ≤800 行）。

use std::collections::HashSet;

use super::prefs::{chain_for, LoadedPref, PreferenceSettings};
use super::{
    build_groups, catalog_fingerprint_of_pools, uniform_take, JavaRandom, OfflineCategory, OfflineDraw, OfflineError, Sha256, ALGORITHM,
    ALGORITHM_WEIGHTED,
};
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
            let non_strict: Vec<usize> = active.iter().enumerate().filter(|(_, pref)| !pref.strict).map(|(index, _)| index).collect();
            if non_strict.is_empty() {
                return Err(OfflineError::WhitelistTooSmall { filtered: filtered.len(), count, names: names_of(&active) });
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
        let reduced: Vec<Material> = pool.iter().filter(|item| !hits.contains(&item.id)).cloned().collect();
        if reduced.len() >= count {
            pool = reduced;
            applied.push(record(&exclude, category_id, "applied", hits.len() as u32));
        } else if exclude.strict {
            return Err(OfflineError::ExcludeTooSmall { name: exclude.name.clone(), removed: hits.len(), left: reduced.len(), count });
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
            applied.push(record(pref, category_id, if differs { "applied" } else { "no-op" }, hits.len() as u32));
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

    Ok(ResolveOutcome { pool, weighted, weights, applied, warnings, whitelist_applied })
}

/// 指数键无放回加权抽样（服务端 `weightedSample` 移植）：k(e) = -ln(u)/w(e)，
/// k 升序取前 count；并列按词条 ID 字典序。每件消耗一次 `nextDouble`（共享同一定性随机流）。
pub fn weighted_sample(pool: &[Material], weights: &[f64], count: usize, random: &mut JavaRandom) -> Vec<Material> {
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
            return Err(OfflineError::PoolTooSmall { label: category.label.clone(), size: outcome.pool.len(), count });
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
    let fingerprint = if any_weighted { preference_aware_fingerprint(&catalog, &applied_all) } else { catalog };
    Ok(OfflineDraw {
        groups: build_groups(&selected),
        fingerprint,
        algorithm: if any_weighted { ALGORITHM_WEIGHTED.to_string() } else { ALGORITHM.to_string() },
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
    pool.iter().filter(|item| matches_selector(pref, item)).map(|item| item.id.clone()).collect()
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
