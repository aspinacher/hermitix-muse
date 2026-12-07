//! 离线抽卡渲染域（CLI）：render_draw_offline / applied_preferences_line /
//! render_draw_offline_json / offline_reproduce_command 与其专属测试。
//! 2026-12-07 自 output.rs 拆出（规则 22：单文件 ≤800 行）。

use std::collections::HashMap;

use muse_core::offline::OfflineDraw;
use muse_core::AppliedPreference;
use crate::output::{format_epoch_utc, status_label};

/// S7 标签筛选：tags 为生效筛选名称（trim + 忽略大小写去重保序），tags_fetched_at 为标签快照拉取时间。
#[allow(clippy::too_many_arguments)] // 渲染全链输入（draw/labels/categories/seed/assoc/tags…），拆 struct 牵动 CLI 多处调用点与测试，收益不抵风险
pub fn render_draw_offline(
    draw: &OfflineDraw,
    labels: &HashMap<String, String>,
    categories: &[String],
    purpose: Option<&str>,
    seed: i64,
    explain: bool,
    pool_fetched_at: u64,
    preference_ids: &[String],
    preference_fetched_at: u64,
    purpose_fetched_at: Option<u64>,
    tags: &[String],
    tags_fetched_at: Option<u64>,
) -> String {
    let mut out = format!(
        "抽卡结果（离线 source: local · 种子 {} · 算法 {}）\n",
        seed, draw.algorithm
    );
    if let Some(purpose) = purpose {
        out.push_str(&format!("抽卡目的：{purpose}\n"));
    }
    if !tags.is_empty() {
        out.push_str(&format!("标签筛选：{}\n", tags.join("、")));
    }
    if !draw.applied.is_empty() {
        out.push_str(&format!(
            "生效偏好：{}\n",
            applied_preferences_line(&draw.applied)
        ));
    }
    out.push_str(&format!(
        "池快照拉取于 {}（离线数据新鲜度以服务端为准）\n偏好快照拉取于 {}（生效偏好链以该时刻配置为准）\n",
        format_epoch_utc(pool_fetched_at),
        format_epoch_utc(preference_fetched_at)
    ));
    if let Some(fetched_at) = purpose_fetched_at {
        out.push_str(&format!(
            "目的快照拉取于 {}（目的词条组合以该时刻配置为准）\n",
            format_epoch_utc(fetched_at)
        ));
    }
    if let Some(fetched_at) = tags_fetched_at {
        out.push_str(&format!(
            "标签快照拉取于 {}（标签名称 → ID 映射以该时刻字典为准）\n",
            format_epoch_utc(fetched_at)
        ));
    }
    for group in &draw.groups {
        out.push_str(&format!("── 第 {} 组 ──\n", group.index));
        for item in &group.items {
            let label = labels
                .get(&item.category)
                .map(String::as_str)
                .unwrap_or(item.category.as_str());
            out.push_str(&format!("[{}] {}\n", label, item.name));
            if !item.summary.is_empty() {
                out.push_str(&format!("{}\n", item.summary));
            }
            if !item.tags.is_empty() {
                out.push_str(&format!("标签：{}\n", item.tags.join("、")));
            }
        }
        out.push('\n');
    }
    if explain {
        let rounds = draw.groups.len();
        out.push_str(&format!(
            "── 复现信息 ──\ncatalogFingerprint: {}\n种子: {}\n算法: {}\n来源: local（离线指纹由本地公式计算，与服务端结果分开归因）\n复现命令: {}\n",
            draw.fingerprint,
            seed,
            draw.algorithm,
            offline_reproduce_command(categories, purpose, rounds, seed, preference_ids, tags)
        ));
    }
    out
}





/// 生效偏好单行摘要：id（name · mode · effect · 命中 N），按服务端 applied 展开顺序（分类槽位 × 链序）。
pub fn applied_preferences_line(applied: &[AppliedPreference]) -> String {
    applied
        .iter()
        .map(|record| {
            format!(
                "{}（{} · {} · {} · 命中 {}）",
                record.id, record.name, record.mode, record.effect, record.matched_count
            )
        })
        .collect::<Vec<_>>()
        .join("；")
}

/// 离线抽卡本地 json（S3/S4/S5）：与服务端信封结构区分——`source: local` 常驻、无 traceId、
/// 无服务端渲染文本（human 才有的内容）；字段 camelCase 与服务端响应对齐（指纹可交叉核对）。
/// poolSnapshotAt/AtEpoch：本地池快照拉取时间（ISO UTC + epoch 秒），供脚本核对数据新鲜度。
/// purposeId/purposeSnapshotAt/AtEpoch：目的通道归因（S5；legacy 通道不输出）。
/// tags/tagsSnapshotAt/AtEpoch：标签筛选归因（S7；无筛选不输出）。
/// algorithm 为实际路径标识；appliedPreferences 为本次生效偏好（服务端 DrawResponse 同字段）。
#[allow(clippy::too_many_arguments)] // JSON 载荷渲染输入同 render_draw_offline，同一取舍
pub fn render_draw_offline_json(
    draw: &OfflineDraw,
    categories: &[String],
    purpose: Option<&str>,
    seed: i64,
    pool_fetched_at: u64,
    preference_ids: &[String],
    preference_fetched_at: u64,
    purpose_fetched_at: Option<u64>,
    tags: &[String],
    tags_fetched_at: Option<u64>,
) -> String {
    let groups: Vec<serde_json::Value> = draw
        .groups
        .iter()
        .map(|group| {
            serde_json::json!({
                "index": group.index,
                "items": group.items.iter().map(|item| serde_json::json!({
                    "id": item.id,
                    "category": item.category,
                    "name": item.name,
                    "summary": item.summary,
                    "tags": item.tags,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut payload = serde_json::json!({
        "source": "local",
        "algorithm": draw.algorithm,
        "seed": seed,
        "categories": categories,
        "groups": groups,
        "poolSnapshotAt": format_epoch_utc(pool_fetched_at),
        "poolSnapshotAtEpoch": pool_fetched_at,
        "preferenceSnapshotAt": format_epoch_utc(preference_fetched_at),
        "preferenceSnapshotAtEpoch": preference_fetched_at,
        "catalogFingerprint": draw.fingerprint,
        "appliedPreferences": draw.applied,
        "reproduceCommand": offline_reproduce_command(categories, purpose, draw.groups.len().max(1), seed, preference_ids, tags),
    });
    // 无偏好时不输出空数组字段（与服务端 DrawResponse「无偏好为空」的可省语义对齐，
    // 同时避免旧脚本把缺省误判为显式清空）。
    if draw.applied.is_empty() {
        payload.as_object_mut().map(|object| object.remove("appliedPreferences"));
    }
    // 目的通道归因（S5）：purposeId + 目的快照时间；legacy 通道不输出（无目的语义）。
    if let (Some(purpose_id), Some(fetched_at)) = (purpose, purpose_fetched_at) {
        payload["purposeId"] = serde_json::json!(purpose_id);
        payload["purposeSnapshotAt"] = serde_json::json!(format_epoch_utc(fetched_at));
        payload["purposeSnapshotAtEpoch"] = serde_json::json!(fetched_at);
    }
    // 标签筛选归因（S7）：生效名称 + 标签快照时间；无筛选不输出（与服务端响应无标签回显对齐，
    // 本地字段只为审计归因，不参与指纹/抽卡逻辑）。
    if !tags.is_empty() {
        payload["tags"] = serde_json::json!(tags);
    }
    if let Some(fetched_at) = tags_fetched_at {
        payload["tagsSnapshotAt"] = serde_json::json!(format_epoch_utc(fetched_at));
        payload["tagsSnapshotAtEpoch"] = serde_json::json!(fetched_at);
    }
    serde_json::to_string_pretty(&payload).unwrap_or_default()
}

/// 离线复现命令（--explain / json 复现）：与远程 reproduce_command 对齐的离线等价命令
/// （轮数取实际组数；显式偏好 ID 原样回显；目的通道走 --purpose 不带 -c，保证同参可复现）。
/// S7 标签筛选：生效名称以 ASCII 逗号回显（clap value_delimiter 同款口径）。
fn offline_reproduce_command(
    categories: &[String],
    purpose: Option<&str>,
    rounds: usize,
    seed: i64,
    preference_ids: &[String],
    tags: &[String],
) -> String {
    let mut command = match purpose {
        Some(purpose_id) => format!("musectl draw --offline --purpose {purpose_id}"),
        None => format!("musectl draw --offline -c {}", categories.join(",")),
    };
    command.push_str(&format!(" -r {rounds} --seed {seed} --format human"));
    if !preference_ids.is_empty() {
        command.push_str(&format!(" --preference {}", preference_ids.join(",")));
    }
    if !tags.is_empty() {
        command.push_str(&format!(" --tags {}", tags.join(",")));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::offline::OfflineGroup;
use muse_core::{DrawGroup, Material};
    fn group() -> DrawGroup {
        DrawGroup {
            index: 1,
            items: vec![Material {
                id: "m1".into(),
                category: "fictional-character".into(),
                name: "宋拾遗".into(),
                summary: "游侠".into(),
                source: "builtin".into(),
                source_url: None,
                tags: vec!["江湖".into()],
                status: "ENABLED".into(),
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
                updated_at: None,
            }],
        }
    }

    fn labels() -> HashMap<String, String> {
        HashMap::from([("fictional-character".to_string(), "虚构人物".to_string())])
    }

    fn offline_draw() -> OfflineDraw {
        OfflineDraw {
            selected: vec![("character".to_string(), vec![group().items[0].clone()])],
            groups: vec![
                OfflineGroup { index: 1, items: vec![group().items[0].clone()] },
                OfflineGroup { index: 2, items: vec![group().items[0].clone()] },
            ],
            fingerprint: "fp-offline".to_string(),
            algorithm: "java-random-v1".to_string(),
            applied: Vec::new(),
        }
    }

    /// 加权路径 + 两条生效偏好的离线结果（S4 渲染 parity 夹具）。
    fn offline_weighted_draw() -> OfflineDraw {
        OfflineDraw {
            applied: vec![
                AppliedPreference {
                    id: "m-cat".into(),
                    name: "权重-分类级".into(),
                    mode: "weight".into(),
                    scope: "category".into(),
                    category: "fictional-character".into(),
                    effect: "applied".into(),
                    matched_count: 5,
                },
                AppliedPreference {
                    id: "m-hot".into(),
                    name: "热度".into(),
                    mode: "weight".into(),
                    scope: "global".into(),
                    category: "fictional-character".into(),
                    effect: "no-op".into(),
                    matched_count: 5,
                },
            ],
            ..offline_draw()
        }
    }

    #[test]
    fn offline_human_marks_source_local_and_explain_cites_local_attribution() {
        let text = render_draw_offline(
            &offline_draw(),
            &labels(),
            &["fictional-character".to_string()],
            None,
            77,
            true,
            1_767_225_600,
            &[],
            1_767_225_600,
            None,
            &[],
            None,
        );
        assert!(text.contains("离线 source: local"), "头部必须显式标注本地来源");
        assert!(text.contains("种子 77"));
        assert!(text.contains("[虚构人物] 宋拾遗"));
        assert!(text.contains("catalogFingerprint: fp-offline"));
        assert!(text.contains("来源: local"));
        assert!(text.contains("池快照拉取于 2026-01-01T00:00:00Z"));
        assert!(text.contains("偏好快照拉取于 2026-01-01T00:00:00Z"));
        assert!(!text.contains("抽卡目的"), "legacy 通道不出现目的行");
        assert!(text.contains("musectl draw --offline -c fictional-character -r 2 --seed 77 --format human"));
    }

    #[test]
    fn offline_json_carries_source_local_and_fingerprint() {
        let text = render_draw_offline_json(
            &offline_draw(),
            &["fictional-character".to_string()],
            None,
            77,
            1_767_225_600,
            &[],
            1_767_225_600,
            None,
            &[],
            None,
        );
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["source"], "local");
        assert_eq!(parsed["algorithm"], "java-random-v1");
        assert_eq!(parsed["seed"], 77);
        assert_eq!(parsed["catalogFingerprint"], "fp-offline");
        assert_eq!(parsed["poolSnapshotAt"], "2026-01-01T00:00:00Z");
        assert_eq!(parsed["poolSnapshotAtEpoch"], 1_767_225_600);
        assert_eq!(parsed["preferenceSnapshotAt"], "2026-01-01T00:00:00Z");
        assert_eq!(parsed["groups"][0]["index"], 1);
        assert_eq!(parsed["groups"][0]["items"][0]["id"], "m1");
        assert_eq!(parsed["groups"][0]["items"][0]["name"], "宋拾遗");
        assert!(parsed.get("traceId").is_none(), "离线结果无服务端 traceId");
        assert!(
            parsed.get("appliedPreferences").is_none(),
            "无偏好的离线 json 不输出空 appliedPreferences（可省语义）"
        );
        assert!(parsed.get("reproduceCommand").is_some(), "离线 json 常驻复现命令");
        assert!(parsed.get("purposeId").is_none(), "legacy 通道离线 json 不输出 purposeId（无目的语义）");
    }

    /// 离线目的通道渲染 parity（S5）：目的行 + 目的快照时间 + 复现命令走 --purpose（不带 -c）；
    /// json 带 purposeId/purposeSnapshotAt* 归因字段，categories 为实际组装出的分类 ID。
    #[test]
    fn offline_purpose_channel_renders_purpose_line_and_reproduce_command() {
        let assembled = vec!["character".to_string(), "fictional-character".to_string()];
        let text = render_draw_offline(
            &offline_draw(),
            &labels(),
            &assembled,
            Some("purpose-1"),
            77,
            true,
            1_767_225_600,
            &[],
            1_767_225_600,
            Some(1_767_273_061),
            &[],
            None,
        );
        assert!(text.contains("抽卡目的：purpose-1"));
        assert!(text.contains("目的快照拉取于 2026-01-01T13:11:01Z"));
        assert!(text.contains(
            "musectl draw --offline --purpose purpose-1 -r 2 --seed 77 --format human"
        ));
        assert!(!text.contains("-c "), "目的通道复现命令不得带 -c（与 --purpose 互斥）");

        let json = render_draw_offline_json(
            &offline_draw(),
            &assembled,
            Some("purpose-1"),
            77,
            1_767_225_600,
            &["pref-1".to_string()],
            1_767_225_600,
            Some(1_767_273_061),
            &[],
            None,
        );
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["purposeId"], "purpose-1");
        assert_eq!(parsed["purposeSnapshotAt"], "2026-01-01T13:11:01Z");
        assert_eq!(parsed["purposeSnapshotAtEpoch"], 1_767_273_061);
        assert_eq!(parsed["categories"][0], "character", "categories 为实际组装出的分类 ID");
        assert!(
            parsed["reproduceCommand"].as_str().unwrap().contains("--purpose purpose-1"),
            "json 复现命令同样走 --purpose"
        );
    }

    #[test]
    fn offline_human_renders_weighted_algorithm_and_applied_preferences() {
        let draw = OfflineDraw {
            algorithm: "java-random-w1".to_string(),
            ..offline_weighted_draw()
        };
        let text = render_draw_offline(
            &draw,
            &labels(),
            &["fictional-character".to_string()],
            None,
            77,
            true,
            1_767_225_600,
            &["m-cat".to_string(), "m-hot".to_string()],
            1_767_225_600,
            None,
            &[],
            None,
        );
        assert!(text.contains("算法 java-random-w1"), "算法必须取实际路径标识");
        assert!(
            text.contains("生效偏好：m-cat（权重-分类级 · weight · applied · 命中 5）；m-hot（热度 · weight · no-op · 命中 5）"),
            "生效偏好须内联展示（id·name·mode·effect·命中数）"
        );
        assert!(
            text.contains("musectl draw --offline -c fictional-character -r 2 --seed 77 --format human --preference m-cat,m-hot"),
            "复现命令须带回显 --preference"
        );
        assert!(text.contains("算法: java-random-w1"));
    }

    #[test]
    fn offline_json_carries_weighted_algorithm_and_applied_preferences() {
        let draw = OfflineDraw {
            algorithm: "java-random-w1".to_string(),
            ..offline_weighted_draw()
        };
        let text = render_draw_offline_json(
            &draw,
            &["fictional-character".to_string()],
            None,
            77,
            1_767_225_600,
            &["m-hot".to_string()],
            1_767_225_600,
            None,
            &[],
            None,
        );
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["algorithm"], "java-random-w1");
        let applied = parsed["appliedPreferences"].as_array().expect("appliedPreferences 数组");
        assert_eq!(applied.len(), 2);
        assert_eq!(applied[0]["id"], "m-cat");
        assert_eq!(applied[0]["effect"], "applied");
        assert_eq!(applied[0]["matchedCount"], 5);
        assert_eq!(applied[1]["effect"], "no-op");
        assert_eq!(parsed["reproduceCommand"], "musectl draw --offline -c fictional-character -r 2 --seed 77 --format human --preference m-hot");
    }
    
}
