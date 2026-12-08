//! 偏好应用域单测（自 prefs_apply.rs 拆出，规则 22：单文件 ≤800 行）。
//! 覆盖：加权抽样、偏好回执 JSON、指纹、白名单交并、strict 失败族。

use super::prefs::{
    parse_preference, LoadedPref, PreferenceParams, PreferenceRow, PreferenceSelector, PreferenceSettings, PreferenceTagRule,
};
use super::prefs_apply::*;
use super::{OfflineCategory, OfflineError, Sha256, ALGORITHM, ALGORITHM_WEIGHTED};
use crate::AppliedPreference;
use crate::Material;

fn settings() -> PreferenceSettings {
    // 现网值：preference.weight.min=100 → 0.1；weight.max=10000 → 10.0；cap.max=100000 → 100.0
    PreferenceSettings { weight_min: 0.1, weight_max: 10.0, cap_max: 100.0, warn_on_fallback: true }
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
            tag_rule: Some(PreferenceTagRule { include: Some(pref.tag_include.clone()), exclude: Some(pref.tag_exclude.clone()) }),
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
fn whitelist_intersect_and_union_define_membership() {
    let pool = vec![material("m0000", &["a", "b"]), material("m0001", &["a"]), material("m0002", &["b"]), material("m0003", &["c"])];
    let mut include_a = base_pref("wa", "whitelist", "global");
    include_a.tag_include = vec!["a".to_string()];
    let mut include_b = base_pref("wb", "whitelist", "global");
    include_b.tag_include = vec!["b".to_string()];
    // intersect（缺省）：a ∩ b = {m0000}，不足 count=2 → 两个 strict 白名单 → 显式失败。
    let error = resolve("character", &pool, &[include_a.clone(), include_b.clone()], 2, &settings()).expect_err("交集不足须显式失败");
    assert!(matches!(error, OfflineError::WhitelistTooSmall { filtered: 1, .. }));
    // union：a ∪ b = {m0000, m0001, m0002}，满足 count=2。
    include_b.union = true;
    let outcome = resolve("character", &pool, &[include_a.clone(), include_b.clone()], 2, &settings()).expect("并集应成功");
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
    let pool = vec![material("m0000", &["hot"]), material("m0001", &[]), material("m0002", &[])];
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
    let pool = vec![material("m0000", &["hot"]), material("m0001", &["hot"]), material("m0002", &["hot"])];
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
    assert_eq!(first, super::to_lower_hex(hasher.finish()));
    assert_eq!(first.len(), 64);
    // applied 变化 ⇒ 指纹变化。
    let mut changed = applied.clone();
    changed[0].matched_count = 3;
    assert_ne!(first, preference_aware_fingerprint(catalog, &changed));
}

#[test]
fn offline_preference_select_is_deterministic_and_flags_weighted() {
    let categories = vec![OfflineCategory { id: "character".to_string(), label: "人物".to_string(), pool: pool(8) }];
    let mut boost = base_pref("w1", "weight", "global");
    boost.entry_ids = vec!["m0001".to_string(), "m0003".to_string()];
    boost.boost = 4.0;
    boost.decay = 0.2;
    let prefs = vec![parse_preference(&row(&boost), &settings())];
    let first = offline_preference_select(&categories, &prefs, &settings(), 20261204, 3).expect("加权抽卡");
    assert_eq!(first.algorithm, ALGORITHM_WEIGHTED);
    assert_eq!(first.applied.len(), 1);
    let second = offline_preference_select(&categories, &prefs, &settings(), 20261204, 3).expect("复现");
    assert_eq!(first.groups, second.groups, "同参可复现");
    assert_eq!(first.fingerprint, second.fingerprint);
    // 无偏好 ⇒ 均匀路径（算法标识回落，且与 offline_uniform_select 同指纹输入）。
    let flat = offline_preference_select(&categories, &[], &settings(), 20261204, 3).expect("空链均匀抽卡");
    assert_eq!(flat.algorithm, ALGORITHM);
    assert!(flat.applied.is_empty());
    // 异 seed 敏感。
    assert_ne!(first.groups, offline_preference_select(&categories, &prefs, &settings(), 20261205, 3).expect("异 seed").groups);
}

#[test]
fn offline_preference_select_pool_too_small_after_filter() {
    let categories = vec![OfflineCategory { id: "character".to_string(), label: "人物".to_string(), pool: pool(3) }];
    let mut whitelist = base_pref("w1", "whitelist", "global");
    whitelist.entry_ids = vec!["m0000".to_string()];
    whitelist.strict = true;
    let prefs = vec![parse_preference(&row(&whitelist), &settings())];
    // strict 白名单命中不足 count ⇒ 解析阶段即失败（服务端同序：resolve 先于池量校验）。
    assert_eq!(
        offline_preference_select(&categories, &prefs, &settings(), 7, 2),
        Err(OfflineError::WhitelistTooSmall { filtered: 1, count: 2, names: "「偏好-w1」".to_string() })
    );
    // 非 strict 白名单被丢弃 ⇒ 回落全池 3 件，满足 count=2。
    let mut loose = whitelist.clone();
    loose.strict = false;
    let loose_prefs = vec![parse_preference(&row(&loose), &settings())];
    let draw = offline_preference_select(&categories, &loose_prefs, &settings(), 7, 2).expect("非 strict 白名单应回落全池");
    assert_eq!(draw.selected[0].1.len(), 2);
}
