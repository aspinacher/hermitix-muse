//! CLI S6 组合抽卡 oracle 回放（设计 §4.2 前置条件 2 的组合通道延伸）：
//! 读取服务端真实代码路径（MuseService.comboTake——在线 drawCombo 与夹具同源）生成的
//! evals/combo-draw-vectors.json（≥1000 组，含约一成失败向量族），对 muse-core 离线组合内核
//! offline_combo_draw 做逐字节回放：选区 ids、快照 JSON、组合指纹、分类序列，
//! 失败向量断言错误文案逐字节一致。任一不一致即证明移植与服务端漂移。
//!
//! 夹具派生公式与 server/.../ComboDrawVectorOracleTest.java 类文档约定一致：
//! name=n-<id>、summary=s-<id>、tags=t-<id>,grp、source=fixture、status=ENABLED；
//! 每槽独立分类池（vec-cat-<slot>）；过滤器 include 打组标签 grp（命中整池）、
//! exclude 打首词条唯一条目标；每第 7 个向量的 grp 改用 UUID 形态 id（守护 TagIndex 映射）。

use muse_core::offline::combo::{offline_combo_draw, TagIndex};
use muse_core::{Combo, ComboSlot, Material, PreferenceTagRule, Tag};
use serde::Deserialize;
use std::collections::HashMap;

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
    #[allow(dead_code)]
    name: String,
    seed: i64,
    combo: VectorCombo,
    /// 分类 id → 词条 id 列表（Rust 侧按公式重建词条）。
    pools: HashMap<String, Vec<String>>,
    tags: Vec<TagRow>,
    expected: Expected,
}

/// 夹具标签行（TagIndex 只用 id/name；其余 Tag 字段与离线匹配无关）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagRow {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorCombo {
    id: String,
    #[allow(dead_code)]
    name: String,
    description: Option<String>,
    status: String,
    slots: Vec<VectorSlot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorSlot {
    slot_index: u32,
    name: String,
    category_id: Option<String>,
    /// null 或无空侧 = 无过滤；含非空侧时按该侧过滤（存储态 JSON 口径）。
    tag_filter: Option<PreferenceTagRule>,
    entry_ids: Option<Vec<String>>,
    count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    picked: Option<Vec<Picked>>,
    snapshot_json: Option<String>,
    fingerprint: Option<String>,
    category_ids: Option<Vec<String>>,
    expected_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Picked {
    #[allow(dead_code)]
    slot_index: u32,
    #[allow(dead_code)]
    slot_name: String,
    ids: Vec<String>,
}

/// 夹具词条重建（ID 派生字段公式与 Java 侧一致）。
fn fixture_material(id: &str) -> Material {
    Material {
        id: id.to_string(),
        category: String::new(),
        name: format!("n-{id}"),
        summary: format!("s-{id}"),
        source: "fixture".to_string(),
        source_url: None,
        tags: vec![format!("t-{id}"), "grp".to_string()],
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
        updated_at: None,
    }
}

#[test]
fn combo_oracle_vectors_replay_byte_for_byte() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest)
        .join("../../evals/combo-draw-vectors.json")
        .canonicalize()
        .expect("evals/combo-draw-vectors.json must exist (server ComboDrawVectorOracleTest generates it)");
    let text = std::fs::read_to_string(&path).expect("read fixture");
    let fixture: Fixture = serde_json::from_str(&text).expect("parse fixture");
    assert_eq!(fixture.algorithm, "java-random-c1");
    assert!(
        fixture.vector_count >= 1000,
        "oracle 向量必须 ≥1000，实际 {}",
        fixture.vector_count
    );
    assert_eq!(fixture.vectors.len(), fixture.vector_count);

    let mut replayed = 0usize;
    let mut failures = 0usize;
    for (index, vector) in fixture.vectors.iter().enumerate() {
        let pools: HashMap<String, Vec<Material>> = vector
            .pools
            .iter()
            .map(|(category, ids)| {
                (category.clone(), ids.iter().map(|id| fixture_material(id)).collect())
            })
            .collect();
        let tags: Vec<Tag> = vector
            .tags
            .iter()
            .map(|row| Tag {
                id: row.id.clone(),
                name: row.name.clone(),
                status: "ACTIVE".to_string(),
                merged_into: None,
                dimension: String::new(),
                created_at: None,
            })
            .collect();
        let tag_index = TagIndex::new(&tags);
        let combo = Combo {
            id: vector.combo.id.clone(),
            name: vector.combo.name.clone(),
            description: vector.combo.description.clone(),
            status: vector.combo.status.clone(),
            slots: vector
                .combo
                .slots
                .iter()
                .map(|slot| ComboSlot {
                    slot_index: slot.slot_index,
                    name: slot.name.clone(),
                    category_id: slot.category_id.clone(),
                    tag_filter: slot.tag_filter.clone(),
                    entry_ids: slot.entry_ids.clone().unwrap_or_default(),
                    count: slot.count,
                })
                .collect(),
            created_at: None,
            updated_at: None,
        };
        match offline_combo_draw(&combo, &pools, &tag_index, vector.seed) {
            Ok(draw) => {
                let expected = vector.expected.picked.as_ref().unwrap_or_else(|| {
                    panic!("vector #{index}（{}）服务端成功但移植失败", vector.name)
                });
                // 选区：平铺 ids 与夹具 picked（按槽序展开）逐项一致
                let flat: Vec<&str> = draw.items.iter().map(|item| item.id.as_str()).collect();
                let expect_ids: Vec<&str> = expected
                    .iter()
                    .flat_map(|picked| picked.ids.iter().map(String::as_str))
                    .collect();
                assert_eq!(
                    flat, expect_ids,
                    "vector #{index}（{}）选区漂移",
                    vector.name
                );
                assert_eq!(
                    draw.snapshot_json,
                    vector.expected.snapshot_json.as_deref().unwrap_or(""),
                    "vector #{index}（{}）快照文本漂移",
                    vector.name
                );
                assert_eq!(
                    draw.fingerprint,
                    vector.expected.fingerprint.as_deref().unwrap_or(""),
                    "vector #{index}（{}）组合指纹漂移",
                    vector.name
                );
                assert_eq!(
                    draw.category_ids,
                    vector.expected.category_ids.clone().unwrap_or_default(),
                    "vector #{index}（{}）分类序列漂移",
                    vector.name
                );
                replayed += 1;
            }
            Err(error) => {
                let expected_error = vector.expected.expected_error.as_ref().unwrap_or_else(|| {
                    panic!(
                        "vector #{index}（{}）移植失败但服务端成功：{error}",
                        vector.name
                    )
                });
                assert_eq!(
                    &error.to_string(),
                    expected_error,
                    "vector #{index}（{}）失败文案漂移",
                    vector.name
                );
                failures += 1;
            }
        }
    }
    assert!(failures >= 50, "失败向量族必须 ≥50，实际 {failures}");
    assert!(replayed >= 900, "成功向量必须 ≥900，实际 {replayed}");
    eprintln!("combo oracle: {replayed} 成功向量 + {failures} 失败向量全部逐字节一致");
}
