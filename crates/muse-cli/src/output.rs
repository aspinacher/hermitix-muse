//! 输出层：human 本地表格渲染 / markdown·text 透传服务端渲染 / json 完整信封 + --explain。

use muse_core::{
    offline::{combo::OfflineComboDraw, combo::ALGORITHM_COMBO, OfflineDraw},
    AppliedPreference, Combo, DeleteResponse, DrawGroup, DrawResponse, Material, MaterialPage,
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
            // 组合通道（S6）：词条行追加「【槽位 X｜分类】」标注，与离线组合渲染的
            // 「槽位 · X」分区保持同一视觉口径（服务端把槽位信息放在 item.slotName）
            out.push_str(&format!(
                "[{}] {}{}\n",
                label,
                item.name,
                slot_annotation(item, label)
            ));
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

/// 组合槽位行内标注（S6，远程 human）：`【槽位 {slot}｜{label}】`。
/// 非组合结果（slotName 缺省）不输出任何标注，legacy/目的通道渲染零变化。
fn slot_annotation(item: &Material, label: &str) -> String {
    match &item.slot_name {
        Some(slot) if !slot.is_empty() => format!("【槽位 {slot}｜{label}】"),
        _ => String::new(),
    }
}

/// draw 输出组装。trace_id 仅 json 信封使用。
/// S7 标签筛选：tags 为本次下发的筛选名称（结果受筛选影响，human 头部与复现命令须带回显）。
pub fn render_draw(
    response: &DrawResponse,
    format: CliFormat,
    labels: &HashMap<String, String>,
    explain: bool,
    preference_ids: &[String],
    tags: &[String],
) -> String {
    let mut out = match format {
        CliFormat::Human => {
            let body = render_human(&response.groups, labels);
            let mut head = format!("抽卡结果（种子 {}，算法 {}）\n", response.seed, response.algorithm);
            if !response.applied_preferences.is_empty() {
                head.push_str(&format!(
                    "生效偏好：{}\n",
                    applied_preferences_line(&response.applied_preferences)
                ));
            }
            if !tags.is_empty() {
                head.push_str(&format!("标签筛选：{}\n", tags.join("、")));
            }
            head.push_str(&body);
            head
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
            reproduce_command(response, preference_ids, tags)
        ));
    }
    out
}

/// 复现命令（--explain）：按本次抽卡实际通道组出等价 musectl 命令（种子已给定即幂等）。
/// S7 标签筛选：tags 为本次下发的筛选名称（结果受筛选影响，复现命令必须带回显）。
fn reproduce_command(response: &DrawResponse, preference_ids: &[String], tags: &[String]) -> String {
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
    if !preference_ids.is_empty() {
        command.push_str(&format!(" --preference {}", preference_ids.join(",")));
    }
    if !tags.is_empty() {
        command.push_str(&format!(" --tags {}", tags.join(",")));
    }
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

/// 离线抽卡 human 渲染（S3/S4/S5）：头部显式标注 source: local（与服务端结果分开归因，设计 §4.2 前置 3）；
/// 次行给出本地池快照拉取时间（审计：离线结果基于该时刻的启用池，新鲜度以服务端为准）；
/// 算法取实际路径（java-random-v1 均匀 / java-random-w1 加权，oracle 双夹具守护），偏好行内联展示。
/// S5 目的通道：purpose 有值时另给出行「抽卡目的」与目的快照拉取时间，复现命令改走 --purpose。
/// S7 标签筛选：tags 为生效筛选名称（trim + 忽略大小写去重保序），tags_fetched_at 为标签快照拉取时间。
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
            draw.algorithm,
            offline_reproduce_command(categories, purpose, rounds, seed, preference_ids, tags)
        ));
    }
    out
}

/// 离线组合抽卡 human 渲染（S6）：头部显式标注 source: local + 算法 `java-random-c1`，
/// 组合行给 id + 名称；词条按槽位分区（徽章「槽位 · {name}」+ 该槽词条，词条行格式与 legacy
/// 卡片行一致：`[分类] 名称` / 摘要 / 标签）；尾部给池快照与标签快照拉取时间（审计归因，
/// 组合通道的槽位池与 tagFilter 名称→ID 匹配都基于这两个时刻的本地数据）。
///
/// 与服务端 `drawCombo` 渲染的对应关系：服务端把组合指纹填进 `catalogFingerprint` 字段
/// （`MuseService.drawCombo` 1771 行），故复现信息沿用同一键名，脚本可按 `catalogFingerprint`
/// 双端交叉核对；组合快照 JSON 原样落在 json 渲染的 `comboSnapshot`。
pub fn render_draw_offline_combo(
    draw: &OfflineComboDraw,
    combo: &Combo,
    labels: &HashMap<String, String>,
    seed: i64,
    explain: bool,
    pool_fetched_at: u64,
    tags_fetched_at: u64,
) -> String {
    let mut out = format!(
        "抽卡结果（离线 source: local · 种子 {seed} · 算法 {ALGORITHM_COMBO}）\n组合：{} · {}\n",
        combo.id, combo.name
    );
    // 槽位分区：items 按槽序平铺，同槽连续成组（slot_name 由 offline_combo_draw 填）
    for (slot_name, items) in combo_slot_sections(draw) {
        let badge = if slot_name.is_empty() {
            "（未命名槽位）"
        } else {
            slot_name.as_str()
        };
        out.push_str(&format!("槽位 · {badge}\n"));
        for item in items {
            let label = labels
                .get(&item.category)
                .map(String::as_str)
                .unwrap_or(item.category.as_str());
            out.push_str(&format!("[{label}] {}\n", item.name));
            if !item.summary.is_empty() {
                out.push_str(&format!("{}\n", item.summary));
            }
            if !item.tags.is_empty() {
                out.push_str(&format!("标签：{}\n", item.tags.join("、")));
            }
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "池快照拉取于 {}（离线数据新鲜度以服务端为准）\n标签快照拉取于 {}（组合槽位 tagFilter 按标签 ID 匹配，以该时刻标签字典为准）\n",
        format_epoch_utc(pool_fetched_at),
        format_epoch_utc(tags_fetched_at)
    ));
    if explain {
        out.push_str(&format!(
            "── 复现信息 ──\ncatalogFingerprint: {}\n种子: {}\n算法: {}\n来源: local（离线指纹由本地公式计算，与服务端结果分开归因）\n复现命令: {}\n",
            draw.fingerprint,
            seed,
            ALGORITHM_COMBO,
            offline_combo_reproduce_command(&combo.id, seed, cli_format_name(CliFormat::Human))
        ));
    }
    out
}

/// 离线组合抽卡本地 json（S6）：与服务端信封结构区分——`source: local` 常驻、无 traceId、
/// 无服务端渲染文本；字段 camelCase 与服务端 DrawResponse 对齐（指纹可交叉核对）。
/// `comboSnapshot` 取 `OfflineComboDraw.snapshot_json`（muse-core 生成的 Jackson 兼容组合快照文本）
/// **解析后的结构化值**：下游需读槽位定义（slotIndex/name/categoryId/tagFilter/entryIds/count），
/// 解析失败（理论不可达）才回落为原样字符串，保证键路径稳定。
/// `items` 为按槽序平铺的单组组合卡，`slotName` 标出所属槽位（服务端同字段）。
/// poolSnapshotAt/AtEpoch、tagsSnapshotAt/AtEpoch：本地两份快照的拉取时间（ISO UTC + epoch 秒）。
pub fn render_draw_offline_combo_json(
    draw: &OfflineComboDraw,
    combo_id: &str,
    seed: i64,
    pool_fetched_at: u64,
    tags_fetched_at: u64,
    format: CliFormat,
) -> String {
    // 组合快照：Jackson 兼容文本 → 结构化值（解析失败回落原样字符串）
    let combo_snapshot: serde_json::Value = serde_json::from_str(&draw.snapshot_json)
        .unwrap_or_else(|_| serde_json::Value::String(draw.snapshot_json.clone()));
    let items: Vec<serde_json::Value> = draw
        .items
        .iter()
        .map(|item| {
            serde_json::json!({
                "id": item.id,
                "category": item.category,
                "name": item.name,
                "summary": item.summary,
                "tags": item.tags,
                "slotName": item.slot_name,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "source": "local",
        "algorithm": ALGORITHM_COMBO,
        "comboId": combo_id,
        "comboSnapshot": combo_snapshot,
        "fingerprint": draw.fingerprint,
        "seed": seed,
        "items": items,
        "poolSnapshotAt": format_epoch_utc(pool_fetched_at),
        "poolSnapshotAtEpoch": pool_fetched_at,
        "tagsSnapshotAt": format_epoch_utc(tags_fetched_at),
        "tagsSnapshotAtEpoch": tags_fetched_at,
        "reproduceCommand": offline_combo_reproduce_command(combo_id, seed, cli_format_name(format)),
    });
    serde_json::to_string_pretty(&payload).unwrap_or_default()
}

/// 组合抽卡槽位分区：把按槽序平铺的 items 切成连续段（同槽位名连续成组）。
/// 组合结果单组、槽序固定，故按连续段切分与服务端 `List.of(new MuseDrawGroup(1, flat))` 同构。
fn combo_slot_sections(draw: &OfflineComboDraw) -> Vec<(String, Vec<&Material>)> {
    let mut sections: Vec<(String, Vec<&Material>)> = Vec::new();
    for item in &draw.items {
        let slot_name = item.slot_name.clone().unwrap_or_default();
        match sections.last_mut() {
            Some((name, items)) if *name == slot_name => items.push(item),
            _ => sections.push((slot_name, vec![item])),
        }
    }
    sections
}

/// 离线组合复现命令（--explain / json 复现）：`musectl --offline draw --combo {id} --seed {seed}`。
/// 组合通道轮数固定 1，故不带 -r（带了反会要求用户记住固定值）；不带 --preference（服务端拒收）。
fn offline_combo_reproduce_command(combo_id: &str, seed: i64, format: &str) -> String {
    format!("musectl --offline draw --combo {combo_id} --seed {seed} --format {format}")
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
    match (purpose, purpose_fetched_at) {
        (Some(purpose_id), Some(fetched_at)) => {
            payload["purposeId"] = serde_json::json!(purpose_id);
            payload["purposeSnapshotAt"] = serde_json::json!(format_epoch_utc(fetched_at));
            payload["purposeSnapshotAtEpoch"] = serde_json::json!(fetched_at);
        }
        _ => {}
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

/// 客户端格式名（复现命令 --format 取值；与 CliFormat::parse 的入参集合一致）。
fn cli_format_name(format: CliFormat) -> &'static str {
    match format {
        CliFormat::Human => "human",
        CliFormat::Markdown => "markdown",
        CliFormat::Json => "json",
        CliFormat::Text => "text",
    }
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
        assert_eq!(
            render_draw(&response, CliFormat::Markdown, &labels(), false, &[], &[]),
            "# 服务端渲染"
        );
        assert_eq!(
            render_draw(&response, CliFormat::Text, &labels(), false, &[], &[]),
            "# 服务端渲染"
        );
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
        let text = render_draw(&response, CliFormat::Human, &labels(), true, &[], &[]);
        assert!(text.contains("catalogFingerprint: fp-1"));
        assert!(text.contains("种子: 7"));
        assert!(text.contains("提示：提示A"));
    }

    #[test]
    fn explain_reproduce_command_carries_explicit_preferences() {
        let response = DrawResponse {
            id: "d1".into(),
            groups: vec![group()],
            format: OutputFormat::Text,
            content: String::new(),
            warnings: Vec::new(),
            created_at: None,
            seed: 7,
            favorite: false,
            note: None,
            algorithm: "java-random-w1".into(),
            catalog_fingerprint: "fp-1".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: vec![AppliedPreference {
                id: "p1".into(),
                name: "热度".into(),
                mode: "weight".into(),
                scope: "global".into(),
                category: "fictional-character".into(),
                effect: "applied".into(),
                matched_count: 1,
            }],
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        };
        let with_prefs = render_draw(
            &response,
            CliFormat::Human,
            &labels(),
            true,
            &["p1".to_string(), "p2".to_string()],
            &[],
        );
        assert!(
            with_prefs.contains("musectl draw -c fictional-character -r 1 --seed 7 --format text --preference p1,p2"),
            "复现命令须带回显请求内的显式偏好 ID"
        );
        assert!(with_prefs.contains("生效偏好：p1（热度 · weight · applied · 命中 1）"));
        let without_prefs = render_draw(&response, CliFormat::Human, &labels(), true, &[], &[]);
        assert!(
            !without_prefs.contains("--preference"),
            "未显式指定偏好时复现命令不得出现 --preference（缺省装载语义不可被固化为显式集合）"
        );
        assert!(without_prefs.contains("生效偏好：p1"), "默认装载的生效偏好仍须展示");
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
        let text = render_draw(&response, CliFormat::Human, &labels(), true, &[], &[]);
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