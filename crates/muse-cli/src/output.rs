//! 输出层：human 本地表格渲染 / markdown·text 透传服务端渲染 / json 完整信封 + --explain。

use muse_core::{
    offline::OfflineDraw, DeleteResponse, DrawGroup, DrawResponse, Material, MaterialPage,
    OutputFormat, RefreshResponse,
};
use serde::Serialize;
use std::collections::HashMap;

/// 输出呈现格式（客户端侧；与服务端 DrawRequest.format 映射见 commands::request_format）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliFormat {
    Human,
    Markdown,
    Json,
    Text,
}

impl CliFormat {
    pub fn parse(value: &str) -> Option<CliFormat> {
        match value {
            "human" => Some(CliFormat::Human),
            "markdown" => Some(CliFormat::Markdown),
            "json" => Some(CliFormat::Json),
            "text" => Some(CliFormat::Text),
            _ => None,
        }
    }

    /// 列表类命令（draws/materials/favorites/refresh）仅支持 human|json：
    /// markdown/text 是 draw 的「服务端渲染文本透传」语义，列表响应没有服务端渲染文本，
    /// 不客户端二次造渲染源（单一渲染源原则）。
    pub fn parse_list(value: &str) -> Option<CliFormat> {
        match value {
            "human" => Some(CliFormat::Human),
            "json" => Some(CliFormat::Json),
            _ => None,
        }
    }
}

/// human 本地渲染（不用于管道；分组标题 + 条目 + 摘要）。
pub fn render_human(groups: &[DrawGroup], labels: &HashMap<String, String>) -> String {
    let mut out = String::new();
    for group in groups {
        out.push_str(&format!("── 组合 {} ──\n", group.index));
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
    out
}

/// draw 输出组装。trace_id 仅 json 信封使用。
pub fn render_draw(
    response: &DrawResponse,
    format: CliFormat,
    labels: &HashMap<String, String>,
    explain: bool,
) -> String {
    let mut out = match format {
        CliFormat::Human => {
            let body = render_human(&response.groups, labels);
            format!("抽卡结果（种子 {}，算法 {}）\n{}", response.seed, response.algorithm, body)
        }
        // markdown/text：服务端渲染文本逐字节透传（与服务端/UI 复制内容一致）
        CliFormat::Markdown | CliFormat::Text => response.content.clone(),
        CliFormat::Json => serde_json::to_string_pretty(&response).unwrap_or_default(),
    };
    for warning in &response.warnings {
        out.push_str(&format!("\n提示：{warning}"));
    }
    if explain {
        out.push_str(&format!(
            "\n── 复现信息 ──\ncatalogFingerprint: {}\n种子: {}\n算法: {}\n复现命令: {}\n",
            response.catalog_fingerprint,
            response.seed,
            response.algorithm,
            reproduce_command(response)
        ));
    }
    out
}

/// 复现命令（--explain）：按本次抽卡实际通道组出等价 musectl 命令（种子已给定即幂等）。
fn reproduce_command(response: &DrawResponse) -> String {
    let mut categories: Vec<String> = Vec::new();
    for group in &response.groups {
        for item in &group.items {
            if !categories.iter().any(|value| value == &item.category) {
                categories.push(item.category.clone());
            }
        }
    }
    let mut command = String::from("musectl draw");
    if let Some(purpose) = &response.purpose_id {
        command.push_str(&format!(" --purpose {purpose}"));
    } else if let Some(combo) = &response.combo_id {
        command.push_str(&format!(" --combo {combo}"));
    } else {
        command.push_str(&format!(" -c {}", categories.join(",")));
    }
    command.push_str(&format!(
        " -r {} --seed {} --format {}",
        response.groups.len().max(1),
        response.seed,
        format_name(response.format)
    ));
    command
}

/// 服务端渲染格式名（复现命令 --format 取值）。
fn format_name(format: OutputFormat) -> &'static str {
    match format {
        OutputFormat::Markdown => "markdown",
        OutputFormat::Json => "json",
        OutputFormat::Text => "text",
    }
}

fn status_label(status: &str) -> &str {
    match status {
        "ENABLED" => "启用",
        "DISABLED" => "停用",
        other => other,
    }
}

fn favorite_mark(favorite: bool) -> &'static str {
    if favorite {
        "★"
    } else {
        "○"
    }
}

fn optional_time(value: Option<&String>) -> &str {
    value.map(String::as_str).unwrap_or("-")
}

/// Unix 秒 → ISO-8601 UTC（`YYYY-MM-DDTHH:MM:SSZ`）。
/// 自包含实现（不引 chrono）：Howard Hinnant `civil_from_days` 算法；
/// 仅用于本地池快照时间戳的审计展示，不参与指纹/抽卡逻辑。
fn format_epoch_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let time_of_day = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time_of_day / 3600,
        (time_of_day % 3600) / 60,
        time_of_day % 60
    )
}

fn item_names(items: &[DrawResponse]) -> Vec<String> {
    items
        .iter()
        .flat_map(|response| response.groups.iter())
        .flat_map(|group| group.items.iter())
        .map(|item| item.name.clone())
        .collect()
}

/// 抽卡历史表（human）：id / 时间 / 收藏 / 种子 / 算法 / 词条 / 备注。
pub fn render_draws(items: &[DrawResponse]) -> String {
    if items.is_empty() {
        return "暂无抽卡历史".to_string();
    }
    let mut out = format!("共 {} 条：\n", items.len());
    for item in items {
        out.push_str(&format!(
            "  {}  {}  种子 {}  [{}]  {}  {}{}\n",
            item.id,
            optional_time(item.created_at.as_ref()),
            item.seed,
            favorite_mark(item.favorite),
            item.algorithm,
            item_names(std::slice::from_ref(item)).join(" / "),
            item.note
                .as_ref()
                .map(|note| format!("  备注：{note}"))
                .unwrap_or_default()
        ));
    }
    out
}

/// 素材分页表（human）：页计数 + 行（id / 状态 / 分类/名称 / 标签 / 更新时间）。
pub fn render_materials(page: &MaterialPage) -> String {
    let mut out = format!(
        "共 {} 条（第 {} 页，每页 {}）：\n",
        page.total, page.page, page.size
    );
    if page.items.is_empty() {
        out.push_str("  （本页无数据）\n");
        return out;
    }
    for item in &page.items {
        out.push_str(&format!(
            "  {}  [{}]  {}/{}  {}  {}\n",
            item.id,
            status_label(&item.status),
            item.category,
            item.name,
            if item.tags.is_empty() {
                String::new()
            } else {
                format!("标签：{}", item.tags.join("、"))
            },
            item.updated_at.as_deref().unwrap_or("-")
        ));
    }
    out
}

/// 单条素材摘要（create/update/停启用操作的 human 输出）。
pub fn render_material(material: &Material) -> String {
    format!(
        "素材 {}：{}/{}（{}）{}\n",
        material.id,
        material.category,
        material.name,
        status_label(&material.status),
        if material.tags.is_empty() {
            String::new()
        } else {
            format!("标签：{}", material.tags.join("、"))
        }
    )
}

/// 删除结果 human 输出。
pub fn render_delete(response: &DeleteResponse) -> String {
    format!("已删除 {}（{}）\n", response.id, response.deleted)
}

/// 收藏切换 human 输出。
pub fn render_history_toggle(response: &DrawResponse) -> String {
    format!(
        "抽卡历史 {} 收藏状态：{}\n",
        response.id,
        if response.favorite { "★ 已收藏" } else { "未收藏" }
    )
}

/// 联网补全摘要（human）：分类明细 + 入库计数 + 告警。
pub fn render_refresh(response: &RefreshResponse) -> String {
    let mut out = format!("联网补全完成：共入库 {} 条\n", response.refreshed_count);
    for category in &response.categories {
        out.push_str(&format!(
            "  {}: 拉取 {} / 入库 {}\n",
            category.category, category.fetched, category.stored
        ));
    }
    for warning in &response.warnings {
        out.push_str(&format!("提示：{warning}\n"));
    }
    out
}

/// json 输出（完整信封，含 traceId）：CLI 管道友好形态。data 为任意业务负载（draw/list/material…）。
pub fn render_envelope<T: Serialize>(data: &T, trace_id: Option<&str>) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "code": 0,
        "message": "ok",
        "data": data,
        "traceId": trace_id,
    }))
    .unwrap_or_default()
}

/// 离线抽卡 human 渲染（S3）：头部显式标注 source: local（与服务端结果分开归因，设计 §4.2 前置 3）；
/// 次行给出本地池快照拉取时间（审计：离线结果基于该时刻的启用池，新鲜度以服务端为准）。
pub fn render_draw_offline(
    draw: &OfflineDraw,
    labels: &HashMap<String, String>,
    categories: &[String],
    seed: i64,
    explain: bool,
    pool_fetched_at: u64,
) -> String {
    let mut out = format!(
        "抽卡结果（离线 source: local · 种子 {} · 算法 {}）\n池快照拉取于 {}（离线数据新鲜度以服务端为准）\n",
        seed,
        muse_core::offline::ALGORITHM,
        format_epoch_utc(pool_fetched_at)
    );
    for group in &draw.groups {
        out.push_str(&format!("── 组合 {} ──\n", group.index));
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
            muse_core::offline::ALGORITHM,
            offline_reproduce_command(categories, rounds, seed)
        ));
    }
    out
}

/// 离线抽卡本地 json（S3）：与服务端信封结构区分——`source: local` 常驻、无 traceId、
/// 无服务端渲染文本（human 才有的内容）；字段 camelCase 与服务端响应对齐（指纹可交叉核对）。
/// poolSnapshotAt/AtEpoch：本地池快照拉取时间（ISO UTC + epoch 秒），供脚本核对数据新鲜度。
pub fn render_draw_offline_json(
    draw: &OfflineDraw,
    categories: &[String],
    seed: i64,
    pool_fetched_at: u64,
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
    serde_json::to_string_pretty(&serde_json::json!({
        "source": "local",
        "algorithm": muse_core::offline::ALGORITHM,
        "seed": seed,
        "categories": categories,
        "groups": groups,
        "poolSnapshotAt": format_epoch_utc(pool_fetched_at),
        "poolSnapshotAtEpoch": pool_fetched_at,
        "catalogFingerprint": draw.fingerprint,
    }))
    .unwrap_or_default()
}

/// 离线复现命令（--explain）：与远程 reproduce_command 对齐的离线等价命令（轮数取实际组数）。
fn offline_reproduce_command(categories: &[String], rounds: usize, seed: i64) -> String {
    format!(
        "musectl draw --offline -c {} -r {} --seed {} --format human",
        categories.join(","),
        rounds,
        seed
    )
}

/// 服务端渲染格式（请求 format 字段；human 映射 markdown——服务端无 human，文本源取 markdown）。
pub fn request_format(format: CliFormat) -> OutputFormat {
    match format {
        CliFormat::Human | CliFormat::Markdown => OutputFormat::Markdown,
        CliFormat::Text => OutputFormat::Text,
        CliFormat::Json => OutputFormat::Json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::offline::OfflineGroup;
    use muse_core::{Material, RefreshCategory, RefreshResponse};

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
                slot_name: None,
                created_at: None,
                updated_at: None,
            }],
        }
    }

    fn labels() -> HashMap<String, String> {
        HashMap::from([("fictional-character".to_string(), "虚构人物".to_string())])
    }

    #[test]
    fn human_render_uses_labels_and_marks_groups() {
        let text = render_human(&[group()], &labels());
        assert!(text.contains("── 组合 1 ──"));
        assert!(text.contains("[虚构人物] 宋拾遗"));
        assert!(text.contains("标签：江湖"));
    }

    #[test]
    fn markdown_and_text_pass_through_server_content() {
        let response = DrawResponse {
            id: "d1".into(),
            groups: vec![group()],
            format: OutputFormat::Markdown,
            content: "# 服务端渲染".into(),
            warnings: Vec::new(),
            created_at: None,
            seed: 42,
            favorite: false,
            note: None,
            algorithm: "java-random-v1".into(),
            catalog_fingerprint: "fp".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: Vec::new(),
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        };
        assert_eq!(render_draw(&response, CliFormat::Markdown, &labels(), false), "# 服务端渲染");
        assert_eq!(render_draw(&response, CliFormat::Text, &labels(), false), "# 服务端渲染");
    }

    #[test]
    fn explain_appends_fingerprint_seed_and_algorithm() {
        let response = DrawResponse {
            id: "d1".into(),
            groups: Vec::new(),
            format: OutputFormat::Text,
            content: String::new(),
            warnings: vec!["提示A".into()],
            created_at: None,
            seed: 7,
            favorite: false,
            note: None,
            algorithm: "java-random-v1".into(),
            catalog_fingerprint: "fp-1".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: Vec::new(),
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        };
        let text = render_draw(&response, CliFormat::Human, &labels(), true);
        assert!(text.contains("catalogFingerprint: fp-1"));
        assert!(text.contains("种子: 7"));
        assert!(text.contains("提示：提示A"));
    }

    #[test]
    fn request_format_maps_human_to_markdown() {
        assert_eq!(request_format(CliFormat::Human), OutputFormat::Markdown);
        assert_eq!(request_format(CliFormat::Json), OutputFormat::Json);
        assert_eq!(request_format(CliFormat::Text), OutputFormat::Text);
    }

    fn draw_history(id: &str, seed: i64, favorite: bool, note: Option<&str>) -> DrawResponse {
        DrawResponse {
            id: id.into(),
            groups: vec![group()],
            format: OutputFormat::Text,
            content: "text".into(),
            warnings: Vec::new(),
            created_at: Some("2026-12-04T00:00:00Z".into()),
            seed,
            favorite,
            note: note.map(str::to_string),
            algorithm: "java-random-v1".into(),
            catalog_fingerprint: "fp".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: Vec::new(),
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        }
    }

    #[test]
    fn list_format_accepts_human_and_json_only() {
        assert_eq!(CliFormat::parse_list("human"), Some(CliFormat::Human));
        assert_eq!(CliFormat::parse_list("json"), Some(CliFormat::Json));
        assert_eq!(CliFormat::parse_list("markdown"), None);
        assert_eq!(CliFormat::parse_list("text"), None);
    }

    #[test]
    fn draws_table_lists_id_seed_favorite_and_note() {
        let text = render_draws(&[
            draw_history("d1", 42, true, Some("备忘")),
            draw_history("d2", 7, false, None),
        ]);
        assert!(text.starts_with("共 2 条"));
        assert!(text.contains("d1"));
        assert!(text.contains("种子 42"));
        assert!(text.contains("[★]"));
        assert!(text.contains("[○]"));
        assert!(text.contains("宋拾遗"));
        assert!(text.contains("备注：备忘"));
        assert_eq!(render_draws(&[]), "暂无抽卡历史");
    }

    #[test]
    fn materials_table_lists_status_category_and_pagination() {
        let page = MaterialPage {
            items: vec![Material {
                id: "m9".into(),
                category: "character".into(),
                name: "钟表匠".into(),
                summary: "修表".into(),
                source: "custom".into(),
                source_url: None,
                tags: vec!["工匠".into()],
                status: "DISABLED".into(),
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
                updated_at: Some("2026-12-04T01:00:00Z".into()),
            }],
            total: 3,
            page: 1,
            size: 20,
        };
        let text = render_materials(&page);
        assert!(text.contains("共 3 条（第 1 页，每页 20）"));
        assert!(text.contains("m9"));
        assert!(text.contains("[停用]"));
        assert!(text.contains("character/钟表匠"));
        assert!(text.contains("标签：工匠"));
    }

    #[test]
    fn refresh_summary_counts_and_warnings() {
        let response = RefreshResponse {
            categories: vec![RefreshCategory {
                category: "plant".into(),
                fetched: 5,
                stored: 2,
            }],
            refreshed_count: 2,
            warnings: vec!["plant: 联网源不可达".into()],
        };
        let text = render_refresh(&response);
        assert!(text.contains("联网补全完成：共入库 2 条"));
        assert!(text.contains("plant: 拉取 5 / 入库 2"));
        assert!(text.contains("提示：plant: 联网源不可达"));
    }

    #[test]
    fn generic_envelope_wraps_list_payload() {
        let text = render_envelope(&vec![draw_history("d1", 1, false, None)], Some("t-9"));
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["code"], 0);
        assert_eq!(parsed["message"], "ok");
        assert_eq!(parsed["traceId"], "t-9");
        assert_eq!(parsed["data"][0]["id"], "d1");
    }

    #[test]
    fn explain_appends_reproduce_command_with_categories_and_seed() {
        let response = draw_history("d1", 99, false, None);
        let text = render_draw(&response, CliFormat::Human, &labels(), true);
        assert!(text.contains("复现命令: musectl draw -c fictional-character -r 1 --seed 99 --format text"));
    }

    fn offline_draw() -> OfflineDraw {
        OfflineDraw {
            selected: vec![("character".to_string(), vec![group().items[0].clone()])],
            groups: vec![
                OfflineGroup { index: 1, items: vec![group().items[0].clone()] },
                OfflineGroup { index: 2, items: vec![group().items[0].clone()] },
            ],
            fingerprint: "fp-offline".to_string(),
        }
    }

    #[test]
    fn offline_human_marks_source_local_and_explain_cites_local_attribution() {
        let text = render_draw_offline(
            &offline_draw(),
            &labels(),
            &["fictional-character".to_string()],
            77,
            true,
            1_767_225_600,
        );
        assert!(text.contains("离线 source: local"), "头部必须显式标注本地来源");
        assert!(text.contains("种子 77"));
        assert!(text.contains("[虚构人物] 宋拾遗"));
        assert!(text.contains("catalogFingerprint: fp-offline"));
        assert!(text.contains("来源: local"));
        assert!(text.contains("池快照拉取于 2026-01-01T00:00:00Z"));
        assert!(text.contains("musectl draw --offline -c fictional-character -r 2 --seed 77 --format human"));
    }

    #[test]
    fn offline_json_carries_source_local_and_fingerprint() {
        let text = render_draw_offline_json(
            &offline_draw(),
            &["fictional-character".to_string()],
            77,
            1_767_225_600,
        );
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["source"], "local");
        assert_eq!(parsed["algorithm"], "java-random-v1");
        assert_eq!(parsed["seed"], 77);
        assert_eq!(parsed["catalogFingerprint"], "fp-offline");
        assert_eq!(parsed["poolSnapshotAt"], "2026-01-01T00:00:00Z");
        assert_eq!(parsed["poolSnapshotAtEpoch"], 1_767_225_600);
        assert_eq!(parsed["groups"][0]["index"], 1);
        assert_eq!(parsed["groups"][0]["items"][0]["id"], "m1");
        assert_eq!(parsed["groups"][0]["items"][0]["name"], "宋拾遗");
        assert!(parsed.get("traceId").is_none(), "离线结果无服务端 traceId");
    }

    #[test]
    fn format_epoch_utc_renders_iso8601() {
        // 黄金向量：1970 纪元、2026-01-01（20454 天）、闰日 2024-02-29、跨月借位与月末边界
        assert_eq!(format_epoch_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_epoch_utc(1_767_225_600), "2026-01-01T00:00:00Z");
        assert_eq!(format_epoch_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_epoch_utc(1_767_273_061), "2026-01-01T13:11:01Z");
        assert_eq!(format_epoch_utc(1_767_225_599), "2025-12-31T23:59:59Z");
    }
}