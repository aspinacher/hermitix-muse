//! CLI S3/S4 oracle 回放（设计 §4.2 前置条件 2）：
//! 读取 Java 服务端真实代码路径生成的两个夹具，对 muse-core 离线内核做逐字节回放：
//! 1. `evals/draw-vectors.json`（≥1000 组均匀路径）→ `offline_uniform_select`（S3）；
//! 2. `evals/preference-draw-vectors.json`（≥1000 组偏好链路径，含加权/均匀回落/严格失败族）
//!    → `offline_preference_select`（S4：白名单/排除/权重四阶段 + 指数键加权 + 偏好指纹）。
//! 任一不一致即证明移植与服务端漂移，离线模式对应能力不得启用。
//!
//! 夹具词条字段派生公式与 `server/.../DrawVectorOracleTest.java` 类文档约定一致：
//! name=n-<id>、summary=s-<id>、tags=t-<id>,shared、source=fixture、
//! appearance=a-<id> 与 background=b-<id> 仅当 ID 尾号（池生成序号）% 5 == 0、updatedAt 固定。
//! 注意：updatedAt 取非零秒的 `2026-01-01T00:00:01`——Java `LocalDateTime.toString()`
//! 会在秒（与纳秒）为 0 时省略该段（`T00:00`），字符串按「服务端序列化原样」参与指纹，
//! 夹具必须避开这类格式歧义段。

use muse_core::offline::prefs::{
    applied_json, chain_for, offline_preference_select, parse_preference, PreferenceRow,
    PreferenceSettings,
};
use muse_core::offline::{offline_uniform_select, OfflineCategory, OfflineError};
use muse_core::{AppliedPreference, Material};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    algorithm: String,
    vector_count: usize,
    vectors: Vec<Vector>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vector {
    seed: i64,
    count: usize,
    categories: Vec<VectorCategory>,
    expected_fingerprint: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorCategory {
    id: String,
    #[allow(dead_code)]
    label: String,
    pool: Vec<String>,
    /// 失败向量的失败分类（及其后分类）无选择结果，缺省为空；偏好夹具失败分类仅登记池。
    #[serde(default)]
    expected: Vec<String>,
}

/// 夹具词条重建：ID 尾号 = Java 生成序号（决定 appearance/background 是否存在）。
fn fixture_material(id: &str, category: &str) -> Material {
    let position: u32 = id
        .rsplit('-')
        .next()
        .expect("fixture id tail")
        .parse()
        .expect("fixture id tail numeric");
    let derived = position % 5 == 0;
    Material {
        id: id.to_string(),
        category: category.to_string(),
        name: format!("n-{id}"),
        summary: format!("s-{id}"),
        source: "fixture".to_string(),
        source_url: None,
        tags: vec![format!("t-{id}"), "shared".to_string()],
        status: "ENABLED".to_string(),
        owner_user_id: None,
        seed_batch: None,
        appearance: derived.then(|| format!("a-{id}")),
        personality: None,
        background: derived.then(|| format!("b-{id}")),
        abilities: None,
        habits: None,
        relations: None,
        current_status: None,
        slot_name: None,
        created_at: None,
        updated_at: Some("2026-01-01T00:00:01".to_string()),
    }
}

#[test]
fn oracle_vectors_replay_byte_for_byte() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest)
        .join("../../evals/draw-vectors.json")
        .canonicalize()
        .expect("evals/draw-vectors.json must exist (server DrawVectorOracleTest generates it)");
    let text = std::fs::read_to_string(&path).expect("read fixture");
    let fixture: Fixture = serde_json::from_str(&text).expect("parse fixture");
    assert_eq!(fixture.algorithm, "java-random-v1");
    assert!(
        fixture.vector_count >= 1000,
        "oracle 向量必须 ≥1000，实际 {}",
        fixture.vector_count
    );
    assert_eq!(fixture.vectors.len(), fixture.vector_count);

    let mut replayed = 0usize;
    for (index, vector) in fixture.vectors.iter().enumerate() {
        let categories: Vec<OfflineCategory> = vector
            .categories
            .iter()
            .map(|category| OfflineCategory {
                id: category.id.clone(),
                label: category.label.clone(),
                pool: category
                    .pool
                    .iter()
                    .map(|id| fixture_material(id, &category.id))
                    .collect(),
            })
            .collect();
        let result = offline_uniform_select(&categories, vector.seed, vector.count)
            .unwrap_or_else(|error| panic!("vector #{index}（seed {}）移植失败: {error}", vector.seed));
        for (position, category) in vector.categories.iter().enumerate() {
            let actual: Vec<&str> = result.selected[position]
                .1
                .iter()
                .map(|material| material.id.as_str())
                .collect();
            let expected: Vec<&str> = category.expected.iter().map(String::as_str).collect();
            assert_eq!(
                actual, expected,
                "vector #{index}（seed {} count {}）分类 {} 选区漂移",
                vector.seed, vector.count, category.id
            );
        }
        assert_eq!(
            result.fingerprint, vector.expected_fingerprint,
            "vector #{index}（seed {} count {}）指纹漂移",
            vector.seed, vector.count
        );
        replayed += 1;
    }
    assert!(replayed >= 1000, "实际回放 {replayed} 组");
}

// ---- S4 偏好向量族回放（evals/preference-draw-vectors.json） ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreferenceFixture {
    vector_count: usize,
    vectors: Vec<PreferenceVector>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreferenceVector {
    seed: i64,
    count: usize,
    settings: PreferenceSettings,
    prefs: Vec<PreferenceRow>,
    categories: Vec<VectorCategory>,
    #[serde(default)]
    expected_error: Option<ExpectedError>,
    #[serde(default)]
    expected_algorithm: Option<String>,
    #[serde(default)]
    expected_fingerprint: Option<String>,
    #[serde(default)]
    expected_applied: Vec<AppliedPreference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpectedError {
    #[serde(rename = "type")]
    kind: String,
    message: String,
}

/// 偏好向量回放：走 Rust 侧完整链（raw → 钳制 → chainFor → resolve → 加权/均匀 → 指纹），
/// 与服务端 draw 同构；失败向量对拍错误类型与文案。
#[test]
fn oracle_preference_vectors_replay_byte_for_byte() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest)
        .join("../../evals/preference-draw-vectors.json")
        .canonicalize()
        .expect("evals/preference-draw-vectors.json must exist (server DrawVectorOracleTest generates it)");
    let text = std::fs::read_to_string(&path).expect("read preference fixture");
    let fixture: PreferenceFixture = serde_json::from_str(&text).expect("parse preference fixture");
    assert!(
        fixture.vector_count >= 1000,
        "偏好 oracle 向量必须 ≥1000，实际 {}",
        fixture.vector_count
    );
    assert_eq!(fixture.vectors.len(), fixture.vector_count);

    let mut replayed = 0usize;
    let mut weighted = 0usize;
    let mut errors = 0usize;
    for (index, vector) in fixture.vectors.iter().enumerate() {
        let categories: Vec<OfflineCategory> = vector
            .categories
            .iter()
            .map(|category| OfflineCategory {
                id: category.id.clone(),
                label: category.label.clone(),
                pool: category
                    .pool
                    .iter()
                    .map(|id| fixture_material(id, &category.id))
                    .collect(),
            })
            .collect();
        // 夹具 raw 偏好即全集（enabled 语义由 Java 装载侧保证，回放不筛）。
        let prefs: Vec<_> = vector
            .prefs
            .iter()
            .map(|row| {
                let mut row = row.clone();
                row.enabled = true;
                parse_preference(&row, &vector.settings)
            })
            .collect();
        if let Some(expected) = &vector.expected_error {
            errors += 1;
            let actual = offline_preference_select(
                &categories,
                &prefs,
                &vector.settings,
                vector.seed,
                vector.count,
            )
            .expect_err(&format!(
                "vector #{index}（seed {}）夹具预期失败但移植成功",
                vector.seed
            ));
            let (kind, message) = error_shape(&actual);
            assert_eq!(
                kind, expected.kind,
                "vector #{index}（seed {}）错误类型漂移（消息：{message}）",
                vector.seed
            );
            assert_eq!(
                message, expected.message,
                "vector #{index}（seed {} count {}）错误文案漂移",
                vector.seed, vector.count
            );
            continue;
        }
        let result = offline_preference_select(
            &categories,
            &prefs,
            &vector.settings,
            vector.seed,
            vector.count,
        )
        .unwrap_or_else(|error| panic!("vector #{index}（seed {}）移植失败: {error}", vector.seed));
        for (position, category) in vector.categories.iter().enumerate() {
            let actual: Vec<&str> = result.selected[position]
                .1
                .iter()
                .map(|material| material.id.as_str())
                .collect();
            let expected: Vec<&str> = category.expected.iter().map(String::as_str).collect();
            assert_eq!(
                actual, expected,
                "vector #{index}（seed {} count {}）分类 {} 选区漂移（算法 {}）",
                vector.seed, vector.count, category.id, result.algorithm
            );
        }
        let expected_algorithm = vector.expected_algorithm.as_deref().expect("夹具缺 expectedAlgorithm");
        assert_eq!(
            result.algorithm, expected_algorithm,
            "vector #{index}（seed {}）算法标识漂移",
            vector.seed
        );
        if expected_algorithm == "java-random-w1" {
            weighted += 1;
        }
        assert_eq!(
            result.fingerprint,
            vector.expected_fingerprint.as_deref().expect("夹具缺 expectedFingerprint"),
            "vector #{index}（seed {} count {}）指纹漂移",
            vector.seed, vector.count
        );
        assert_eq!(
            result.applied, vector.expected_applied,
            "vector #{index}（seed {} count {}）生效偏好记录漂移",
            vector.seed, vector.count
        );
        // 指纹输入内的摘要 JSON 与 applied 记录同构（Jackson 形态守护）。
        assert_eq!(
            applied_json(&result.applied),
            applied_json(&vector.expected_applied),
            "vector #{index}（seed {}）摘要 JSON 形态漂移",
            vector.seed
        );
        replayed += 1;
    }
    assert!(replayed >= 700, "非失败向量回放 {replayed} 组");
    assert!(weighted >= 50, "加权向量回放 {weighted} 组（覆盖不足）");
    assert!(errors >= 50, "失败族向量回放 {errors} 组（覆盖不足）");
}

/// 错误 →（类型名, 文案）；类型名与 Java 夹具 `errorTypeOf` 约定一致。
/// S5 目的组装/缓存口径四类与 S7 标签筛选错误族，Java 夹具暂无对应向量（组装/筛选层分别由
/// CLI parity 冒烟与 tags 单测守护），此处仅保证 match 穷尽，名称沿用 Rust 变体名。
fn error_shape(error: &OfflineError) -> (&'static str, String) {
    match error {
        OfflineError::WhitelistTooSmall { .. } => ("WhitelistTooSmall", error.to_string()),
        OfflineError::ExcludeTooSmall { .. } => ("ExcludeTooSmall", error.to_string()),
        OfflineError::PoolTooSmall { .. } => ("PoolTooSmall", error.to_string()),
        OfflineError::InvalidCount => ("InvalidCount", error.to_string()),
        OfflineError::PurposeNoTerms { .. } => ("PurposeNoTerms", error.to_string()),
        OfflineError::PurposeAllDisabled { .. } => ("PurposeAllDisabled", error.to_string()),
        OfflineError::PurposeDuplicateTerm { .. } => ("PurposeDuplicateTerm", error.to_string()),
        OfflineError::PreferenceNotApplicable { .. } => ("PreferenceNotApplicable", error.to_string()),
        OfflineError::SlotPoolTooSmall { .. } => ("SlotPoolTooSmall", error.to_string()),
        OfflineError::ComboNoSlots { .. } => ("ComboNoSlots", error.to_string()),
        // S7 标签筛选错误族：Java 夹具暂无对应向量（筛选层由 muse-core tags 单测 + CLI parity 冒烟守护），
        // 此处仅保证 match 穷尽，名称沿用 Rust 变体名。
        OfflineError::TagFilterDisabled => ("TagFilterDisabled", error.to_string()),
        OfflineError::TagFilterTooMany { .. } => ("TagFilterTooMany", error.to_string()),
        OfflineError::TagNotFound { .. } => ("TagNotFound", error.to_string()),
        OfflineError::TagDisabled { .. } => ("TagDisabled", error.to_string()),
        OfflineError::TagMergeChainBroken { .. } => ("TagMergeChainBroken", error.to_string()),
        OfflineError::TagMergeTargetMissing { .. } => ("TagMergeTargetMissing", error.to_string()),
        OfflineError::TagNoIntersection { .. } => ("TagNoIntersection", error.to_string()),
    }
}

/// 链排序守护：分类级 > 全局级、priority 降序、createdAt 升序、id 字典序（与 Java chainFor 对拍由向量族覆盖）。
#[test]
fn oracle_preference_chain_orders_like_server() {
    // 夹具中存在双偏好混合 scope 的向量（见 preferenceFixtureCoversDimensions 的 categoryScope 断言），
    // 这里单独守护排序键在 Rust 侧的确定性与 createdAt 零秒规范化。
    let vector = fixture_vectors()
        .into_iter()
        .find(|vector| {
            vector.prefs.len() == 2
                && vector.prefs.iter().any(|pref| pref.scope == "category")
                && vector.expected_error.is_none()
        })
        .expect("夹具须含分类级+全局级双偏好向量");
    let prefs: Vec<_> = vector
        .prefs
        .iter()
        .map(|row| {
            let mut row = row.clone();
            row.enabled = true;
            parse_preference(&row, &vector.settings)
        })
        .collect();
    let chain = chain_for(&prefs, "vec-cat-0");
    assert_eq!(chain.len(), 2, "vec-cat-0 槽位应同时含分类级与全局级");
    assert_eq!(chain[0].scope, "category", "分类级排首");
}

fn fixture_vectors() -> Vec<PreferenceVector> {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest)
        .join("../../evals/preference-draw-vectors.json")
        .canonicalize()
        .expect("evals/preference-draw-vectors.json must exist");
    let text = std::fs::read_to_string(&path).expect("read preference fixture");
    let fixture: PreferenceFixture = serde_json::from_str(&text).expect("parse preference fixture");
    fixture.vectors
}