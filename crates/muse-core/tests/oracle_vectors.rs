//! CLI S3 oracle 回放（设计 §4.2 前置条件 2）：
//! 读取 Java 服务端真实代码路径生成的 `evals/draw-vectors.json`（≥1000 组，
//! 跨种子 × 池规模 × count × 分类数），对 `muse_core::offline::offline_uniform_select`
//! 做选区与指纹逐字节回放；任一不一致即证明移植与服务端漂移，离线模式不得启用。
//!
//! 夹具词条字段派生公式与 `server/.../DrawVectorOracleTest.java` 类文档约定一致：
//! name=n-<id>、summary=s-<id>、tags=t-<id>,shared、source=fixture、
//! appearance=a-<id> 与 background=b-<id> 仅当 ID 尾号（池生成序号）% 5 == 0、updatedAt 固定。
//! 注意：updatedAt 取非零秒的 `2026-01-01T00:00:01`——Java `LocalDateTime.toString()`
//! 会在秒（与纳秒）为 0 时省略该段（`T00:00`），字符串按「服务端序列化原样」参与指纹，
//! 夹具必须避开这类格式歧义段。

use muse_core::offline::{offline_uniform_select, OfflineCategory};
use muse_core::Material;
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