//! 组合抽卡通道（CLI S6）：`java-random-c1` 的 Rust 移植与服务端等价实现。
//!
//! 与服务端 `MuseService.drawCombo` 的口径逐字节对齐（oracle 向量守护，见
//! `evals/combo-draw-vectors.json`，由服务端 `MuseService.comboTake` 同源生成）：
//! 1. 槽位候选池装载（D7）：`entryIds` 显式词条（过滤停用/不可访问）优先；否则 `categoryId` 启用池；
//!    再按槽位 `tagFilter`（include 命中保留、exclude 命中剔除，均按标签 **ID** 匹配）；
//! 2. 每槽池按词条 ID 字典序重排（ASCII ID 下与 Java `String.compareTo` 一致）；
//! 3. `slot_seed(i)` = SHA-256("combo-seed-v1|seed|comboId|slotIndex") 前 8 字节（大端）派生槽位子种子；
//! 4. 槽内降序 Fisher-Yates 无放回取前 `count`（与 `uniform_take` 同流，但每槽独立随机实例）；
//! 5. `combo_fingerprint` = SHA-256(组合快照 JSON + 各槽位定义字段 + 各槽位候选池词条摘要)，
//!    字段逐字段 0x1F 分隔、null → 单字节 0x00（与服务端 `updateDigest` 一致）；
//! 6. 组合快照 JSON 为 Jackson 兼容文本（LinkedHashMap 键序、紧凑无空格、null 显式、空侧省略）。
//!
//! 与均匀/偏好路径的差异：组合通道**不接入偏好链**（服务端 400「偏好语义锚定目的」），
//! 无目录指纹（用组合自身快照指纹），一次抽取 = 单组组合卡（items 按槽位序平铺、带 `slotName`）。

use crate::{Combo, ComboSlot, Material, Tag};
use std::collections::{HashMap, HashSet};

use super::{update_field, JavaRandom, OfflineError, Sha256, to_lower_hex};

/// java-random-c1 组合通道算法标识（与服务端 `MuseService.DRAW_ALGORITHM_COMBO` 一致）。
pub const ALGORITHM_COMBO: &str = "java-random-c1";

/// 标签索引（S6 离线组合 tagFilter 匹配 / S7 离线标签筛选共用）：名称 → ID + ID → 状态行。
///
/// 组合槽位 `tagFilter` 的 include/exclude 与抽卡 `--tags` 存的都是**标签 ID / 名称**混合入口：
/// 服务端 `requireTag` 按 ID 校验、`resolveTagFilterGroups` 按名称解析，而池快照词条的 `tags`
/// 是**名称**逗号串（API 投影）。种子标签 V11 `id=name`，后续经素材写入注册的标签 id 为 UUID——
/// 离线匹配合必须做名称→ID 映射，否则 UUID 标签的过滤会静默失配。名称全局唯一（`muse_tag` 唯一键），
/// 故 name → id 是函数；`by_id` 额外承载 status/mergedInto，供 S7 复现服务端合并链归一口径
/// （筛选新名须命中已合并旧名的存量词条——关联行不物理迁移）。
#[derive(Debug, Clone, Default)]
pub struct TagIndex {
    by_name: HashMap<String, String>,
    pub(crate) by_id: HashMap<String, TagStatus>,
}

/// 标签状态行（离线合并链归一用）：status = ACTIVE / MERGED / DISABLED；merged_into 指向归一目标。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagStatus {
    pub status: String,
    pub merged_into: Option<String>,
}

impl TagIndex {
    pub fn new(tags: &[Tag]) -> Self {
        let mut by_name = HashMap::with_capacity(tags.len());
        let mut by_id = HashMap::with_capacity(tags.len());
        for tag in tags {
            by_name.entry(tag.name.clone()).or_insert_with(|| tag.id.clone());
            by_id.entry(tag.id.clone()).or_insert_with(|| TagStatus {
                status: tag.status.clone(),
                merged_into: tag.merged_into.clone(),
            });
        }
        Self { by_name, by_id }
    }

    /// 名称 → ID（未注册名称无映射）。
    pub fn id_of(&self, name: &str) -> Option<&str> {
        self.by_name.get(name).map(String::as_str)
    }

    /// ID → 状态行（未注册 ID 无映射）。
    pub fn status_of(&self, id: &str) -> Option<&TagStatus> {
        self.by_id.get(id)
    }

    /// 词条标签名称集合 → 标签 ID 集合（未注册名称无 ID，不参与匹配）。
    pub fn material_tag_ids(&self, material: &Material) -> HashSet<String> {
        material
            .tags
            .iter()
            .filter_map(|name| self.by_name.get(name).cloned())
            .collect()
    }
}

/// 离线组合抽卡结果（单组组合卡 + 快照文本 + 组合指纹）。
#[derive(Debug, Clone, PartialEq)]
pub struct OfflineComboDraw {
    /// 平铺词条：按槽位序展开，`slot_name` 已填（服务端 `flat` 同构）。
    pub items: Vec<Material>,
    /// 组合快照 JSON（Jackson 兼容文本，与服务端 `comboSnapshotJson` 逐字节一致）。
    pub snapshot_json: String,
    /// 组合指纹（`java-random-c1`，替代目录指纹）。
    pub fingerprint: String,
    /// 去重后的槽位分类 ID（顺序 = 首现顺序；服务端 `categoryIds` 同口径）。
    pub category_ids: Vec<String>,
}

/// `slot_seed(i)`（D5）：SHA-256("combo-seed-v1|seed|comboId|slotIndex") 前 8 字节大端有符号长整型。
/// 与服务端 `MuseService.slotSeed` 逐字节一致（黄金值由 Python hashlib 独立计算，见测试）。
pub fn combo_slot_seed(seed: i64, combo_id: &str, slot_index: u32) -> i64 {
    let payload = format!("combo-seed-v1|{seed}|{combo_id}|{slot_index}");
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    let digest = hasher.finish();
    let mut value: u64 = 0;
    for byte in digest.iter().take(8) {
        value = (value << 8) | u64::from(*byte);
    }
    value as i64
}

/// 组合快照 JSON（Jackson `ObjectMapper` 兼容：紧凑、键序固定、null 显式、空侧省略）。
///
/// 与服务端 `drawCombo` 的 `snapshot` LinkedHashMap 序列化逐字节一致：
/// - 顶层键序：`id` / `name` / `description`（null 显式）/ `status` / `slots`；
/// - 槽位键序：`slotIndex` / `name` / `categoryId`（null 显式）/ `tagFilter`（null 显式）/
///   `entryIds`（null 显式）/ `count`——**draw 时快照六键恒写**（`drawCombo` 的 slotSnapshot
///   对 null 侧 put null；与 `comboApi` 列表回显「空侧省略键」不同，指纹与复现以 draw 快照为准）；
/// - `tagFilter` 文本 = 存储态 `tag_filter_json`（`tagFilterJson()`：仅非空侧、include 先、空两侧 → `{}`）；
/// - `entryIds` 文本 = 存储态 `entry_ids_json`（非空才存 → 空数组等价于不写）。
pub fn combo_snapshot_json(combo: &Combo) -> String {
    let mut out = String::from("{\"id\":");
    out.push_str(&json_string(&combo.id));
    out.push_str(",\"name\":");
    out.push_str(&json_string(&combo.name));
    out.push_str(",\"description\":");
    match &combo.description {
        Some(text) => out.push_str(&json_string(text)),
        None => out.push_str("null"),
    }
    out.push_str(",\"status\":");
    out.push_str(&json_string(&combo.status));
    out.push_str(",\"slots\":[");
    for (index, slot) in combo.slots.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&slot_snapshot_json(slot));
    }
    out.push_str("]}");
    out
}

/// 单槽位快照 JSON（键序与空侧省略规则见 `combo_snapshot_json`）。
fn slot_snapshot_json(slot: &ComboSlot) -> String {
    let mut out = String::from("{\"slotIndex\":");
    out.push_str(&slot.slot_index.to_string());
    out.push_str(",\"name\":");
    out.push_str(&json_string(&slot.name));
    out.push_str(",\"categoryId\":");
    match &slot.category_id {
        Some(id) if !id.is_empty() => out.push_str(&json_string(id)),
        _ => out.push_str("null"),
    }
    // tagFilter：draw 快照恒写该键（存储态 JSON 非空 → 对象，否则 null）。
    // 注意与 comboApi 列表回显的差异：回显「空侧省略键」，此处 null 显式（服务端 slotSnapshot 口径）。
    let include = slot
        .tag_filter
        .as_ref()
        .map(|rule| rule.include.clone())
        .unwrap_or_default();
    let exclude = slot
        .tag_filter
        .as_ref()
        .map(|rule| rule.exclude.clone())
        .unwrap_or_default();
    out.push_str(",\"tagFilter\":");
    if include.is_empty() && exclude.is_empty() {
        out.push_str("null");
    } else {
        out.push_str(&tag_filter_json(&include, &exclude));
    }
    // entryIds：draw 快照恒写该键（存储态非空 → 数组，否则 null）。
    out.push_str(",\"entryIds\":");
    if slot.entry_ids.is_empty() {
        out.push_str("null");
    } else {
        out.push_str(&json_string_array(&slot.entry_ids));
    }
    out.push_str(",\"count\":");
    out.push_str(&slot.count.to_string());
    out.push('}');
    out
}

/// 槽位 `tag_filter_json` 存储态文本（`tagFilterJson()`）：仅非空侧、include 先、空两侧 → `{}`。
fn tag_filter_json(include: &[String], exclude: &[String]) -> String {
    let mut out = String::from("{");
    let mut first = true;
    if !include.is_empty() {
        out.push_str("\"include\":");
        out.push_str(&json_string_array(include));
        first = false;
    }
    if !exclude.is_empty() {
        if !first {
            out.push(',');
        }
        out.push_str("\"exclude\":");
        out.push_str(&json_string_array(exclude));
    }
    out.push('}');
    out
}

/// 组合指纹（D6）：SHA-256(快照 JSON + 各槽位定义字段 + 各槽位候选池词条摘要)。
///
/// 与服务端 `comboFingerprint` 逐字段一致；`slot_pools` 键 = slot_index，值为**已按 ID 排序**的候选池。
/// 指纹输入里的 `entryIdsJson`/`tagFilterJson` 用存储态文本（null → 空串，见 `update_field` 语义）。
/// **快照 JSON 本身也是一个字段**（服务端 `updateDigest(digest, snapshotJson)`：快照字节 + 0x1F，
/// 不是裸 update——真机探针实测定位的第一类漂移点）。
pub fn combo_fingerprint(
    snapshot_json: &str,
    combo: &Combo,
    slot_pools: &HashMap<u32, Vec<Material>>,
) -> String {
    let mut hasher = Sha256::new();
    update_field(&mut hasher, Some(snapshot_json));
    for slot in &combo.slots {
        update_field(&mut hasher, Some(&slot.slot_index.to_string()));
        update_field(&mut hasher, Some(slot.name.as_str()));
        update_field(
            &mut hasher,
            Some(slot.category_id.as_deref().unwrap_or("")),
        );
        // 存储态 JSON 文本（null → 空串）：entryIds 非空才存；tagFilter 至少一侧非空才存。
        let entry_text = if slot.entry_ids.is_empty() {
            String::new()
        } else {
            json_string_array(&slot.entry_ids)
        };
        update_field(&mut hasher, Some(&entry_text));
        let include = slot
            .tag_filter
            .as_ref()
            .map(|rule| rule.include.clone())
            .unwrap_or_default();
        let exclude = slot
            .tag_filter
            .as_ref()
            .map(|rule| rule.exclude.clone())
            .unwrap_or_default();
        let filter_text = if include.is_empty() && exclude.is_empty() {
            String::new()
        } else {
            tag_filter_json(&include, &exclude)
        };
        update_field(&mut hasher, Some(&filter_text));
        update_field(&mut hasher, Some(&slot.count.to_string()));
        for item in slot_pools.get(&slot.slot_index).unwrap_or(&Vec::new()) {
            update_field(&mut hasher, Some(item.id.as_str()));
            update_field(&mut hasher, Some(item.name.as_str()));
            update_field(&mut hasher, Some(item.summary.as_str()));
            update_field(&mut hasher, Some(item.tags.join(",").as_str()));
        }
    }
    to_lower_hex(hasher.finish())
}

/// 离线组合抽卡（S6）：槽位池装载 → slot_seed 派生 → 槽内均匀无放回 → 单组组合卡 + 快照/指纹。
///
/// - `pools`：分类 ID → 启用池（`bootstrap --with-pools` 拉取的快照；entryIds 反查用全局索引）；
/// - `tag_index`：标签名称 → ID 索引（`bootstrap --with-pools` 同批拉取的标签快照构建）；
/// - 池不足报 `OfflineError::SlotPoolTooSmall`（与服务端 400 文案逐字节一致）；
/// - 空槽位报 `OfflineError::ComboNoSlots`（镜像服务端 `组合「name」没有槽位`）。
pub fn offline_combo_draw(
    combo: &Combo,
    pools: &HashMap<String, Vec<Material>>,
    tag_index: &TagIndex,
    seed: i64,
) -> Result<OfflineComboDraw, OfflineError> {
    if combo.slots.is_empty() {
        return Err(OfflineError::ComboNoSlots { name: combo.name.clone() });
    }
    // 全局词条索引：ID → 词条（entryIds 反查；固定按分类 ID 字典序取先，保证病态快照下的确定性）。
    let mut index: HashMap<&str, &Material> = HashMap::new();
    let mut pool_keys: Vec<&str> = pools.keys().map(String::as_str).collect();
    pool_keys.sort_unstable();
    for category in pool_keys {
        for material in &pools[category] {
            index.entry(material.id.as_str()).or_insert(material);
        }
    }

    let mut items: Vec<Material> = Vec::new();
    let mut slot_pools: HashMap<u32, Vec<Material>> = HashMap::new();
    let mut category_ids: Vec<String> = Vec::new();
    for slot in &combo.slots {
        let mut pool = build_slot_pool(slot, pools, &index, tag_index);
        pool.sort_by(|a, b| a.id.cmp(&b.id));
        if pool.len() < slot.count as usize {
            return Err(OfflineError::SlotPoolTooSmall {
                name: slot.name.clone(),
                size: pool.len(),
                count: slot.count as usize,
            });
        }
        // 每槽独立随机实例（slot_seed 派生），槽内降序 Fisher-Yates 取前 count。
        let mut random = JavaRandom::new(combo_slot_seed(seed, &combo.id, slot.slot_index));
        let mut shuffled = pool.clone();
        for position in (1..shuffled.len()).rev() {
            let other = random.next_int(position as i32 + 1) as usize;
            shuffled.swap(position, other);
        }
        for mut item in shuffled.into_iter().take(slot.count as usize) {
            item.slot_name = Some(slot.name.clone());
            items.push(item);
        }
        if let Some(category) = slot.category_id.as_ref().filter(|id| !id.is_empty()) {
            if !category_ids.iter().any(|value| value == category) {
                category_ids.push(category.clone());
            }
        }
        slot_pools.insert(slot.slot_index, pool);
    }

    let snapshot_json = combo_snapshot_json(combo);
    let fingerprint = combo_fingerprint(&snapshot_json, combo, &slot_pools);
    Ok(OfflineComboDraw {
        items,
        snapshot_json,
        fingerprint,
        category_ids,
    })
}

/// 槽位候选池装载（D7，镜像 `buildSlotPool`）：
/// entryIds 显式词条（快照内可见即可参与）优先；否则 categoryId 启用池；再按 tagFilter 过滤。
fn build_slot_pool(
    slot: &ComboSlot,
    pools: &HashMap<String, Vec<Material>>,
    index: &HashMap<&str, &Material>,
    tag_index: &TagIndex,
) -> Vec<Material> {
    let mut pool: Vec<Material> = if !slot.entry_ids.is_empty() {
        // 显式词条按 V12 语义过滤停用（快照即启用池）；不可访问/不存在词条静默跳过（服务端同）。
        slot.entry_ids
            .iter()
            .filter_map(|id| index.get(id.as_str()))
            .map(|item| (*item).clone())
            .collect()
    } else if let Some(category) = slot.category_id.as_ref().filter(|id| !id.is_empty()) {
        pools.get(category).cloned().unwrap_or_default()
    } else {
        Vec::new()
    };
    let include = slot
        .tag_filter
        .as_ref()
        .map(|rule| rule.include.clone())
        .unwrap_or_default();
    let exclude = slot
        .tag_filter
        .as_ref()
        .map(|rule| rule.exclude.clone())
        .unwrap_or_default();
    // include：保留命中任一标签 ID 的词条（服务端 listMaterialIdsByTagIds 的 IN 语义）。
    if !include.is_empty() {
        let wanted: HashSet<&str> = include.iter().map(String::as_str).collect();
        pool.retain(|item| {
            let ids = tag_index.material_tag_ids(item);
            ids.iter().any(|id| wanted.contains(id.as_str()))
        });
    }
    // exclude：剔除命中任一标签 ID 的词条（先 include 后 exclude，服务端同序）。
    if !exclude.is_empty() {
        let unwanted: HashSet<&str> = exclude.iter().map(String::as_str).collect();
        pool.retain(|item| {
            let ids = tag_index.material_tag_ids(item);
            !ids.iter().any(|id| unwanted.contains(id.as_str()))
        });
    }
    pool
}

/// Jackson 兼容 JSON 字符串转义（默认 `ObjectMapper` 行为：引号/反斜杠/控制字符转义，非 ASCII 原样）。
pub(crate) fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{09}' => out.push_str("\\t"),
            '\u{0A}' => out.push_str("\\n"),
            '\u{0C}' => out.push_str("\\f"),
            '\u{0D}' => out.push_str("\\r"),
            control if (control as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Jackson 兼容紧凑字符串数组（无空格、null 不出现——Vec 语义）。
pub(crate) fn json_string_array(values: &[String]) -> String {
    let mut out = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(value));
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ComboSlot, PreferenceTagRule};

    fn material(id: &str, category: &str, tags: &[&str]) -> Material {
        Material {
            id: id.to_string(),
            category: category.to_string(),
            name: format!("名称-{id}"),
            summary: format!("摘要-{id}"),
            source: "builtin".to_string(),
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

    fn slot(index: u32, name: &str, category: Option<&str>, count: u32) -> ComboSlot {
        ComboSlot {
            slot_index: index,
            name: name.to_string(),
            category_id: category.map(str::to_string),
            tag_filter: None,
            entry_ids: Vec::new(),
            count,
        }
    }

    fn combo(slots: Vec<ComboSlot>) -> Combo {
        Combo {
            id: "combo-1".to_string(),
            name: "组合甲".to_string(),
            description: None,
            status: "ENABLED".to_string(),
            slots,
            created_at: None,
            updated_at: None,
        }
    }

    fn pools(entries: &[(&str, Vec<Material>)]) -> HashMap<String, Vec<Material>> {
        entries
            .iter()
            .map(|(category, items)| (category.to_string(), items.clone()))
            .collect()
    }

    /// slot_seed 黄金值（Python hashlib 独立计算，避免 Rust/Java 自证）。
    #[test]
    fn combo_slot_seed_matches_independent_sha256_truncation() {
        assert_eq!(combo_slot_seed(12345, "combo-1", 0), -4247864947710969375);
        assert_eq!(combo_slot_seed(12345, "combo-1", 1), 9104109303588517141);
        assert_eq!(combo_slot_seed(-1, "c", 2), 4700435060120789533);
        assert_eq!(combo_slot_seed(0, "x", 0), 1053058340294435424);
        assert_eq!(combo_slot_seed(i64::MAX, "combo-2", 3), 5191486389226320578);
        assert_eq!(combo_slot_seed(i64::MIN, "combo-3", 0), 8115304793364206029);
    }

    /// 快照 JSON 与 Jackson LinkedHashMap 序列化逐字节同构：键序恒六键、null 显式、空侧省略、紧凑无空格。
    #[test]
    fn combo_snapshot_json_matches_jackson_shape() {
        let subject = combo(vec![
            slot(0, "主角", Some("character"), 1),
            {
                let mut gear = slot(1, "gear", Some("weapon"), 2);
                gear.tag_filter = Some(PreferenceTagRule {
                    include: vec!["金属".to_string()],
                    exclude: vec![],
                });
                gear
            },
            {
                let mut prop = slot(2, "prop", None, 1);
                prop.entry_ids = vec!["p1".to_string(), "p2".to_string()];
                prop.tag_filter = Some(PreferenceTagRule {
                    include: vec![],
                    exclude: vec!["易碎".to_string()],
                });
                prop
            },
            // 空两侧 tagFilter（服务端存储态即 null）与空 entryIds（同）恒写 null 键。
            {
                let mut empty_slot = slot(3, "空约束", Some("prop"), 1);
                empty_slot.tag_filter = Some(PreferenceTagRule {
                    include: vec![],
                    exclude: vec![],
                });
                empty_slot
            },
        ]);
        assert_eq!(
            combo_snapshot_json(&subject),
            concat!(
                "{\"id\":\"combo-1\",\"name\":\"组合甲\",\"description\":null,",
                "\"status\":\"ENABLED\",\"slots\":[",
                "{\"slotIndex\":0,\"name\":\"主角\",\"categoryId\":\"character\",\"tagFilter\":null,\"entryIds\":null,\"count\":1},",
                "{\"slotIndex\":1,\"name\":\"gear\",\"categoryId\":\"weapon\",",
                "\"tagFilter\":{\"include\":[\"金属\"]},\"entryIds\":null,\"count\":2},",
                "{\"slotIndex\":2,\"name\":\"prop\",\"categoryId\":null,",
                "\"tagFilter\":{\"exclude\":[\"易碎\"]},\"entryIds\":[\"p1\",\"p2\"],\"count\":1},",
                "{\"slotIndex\":3,\"name\":\"空约束\",\"categoryId\":\"prop\",\"tagFilter\":null,\"entryIds\":null,\"count\":1}",
                "]}"
            )
        );
    }

    /// 真机黄金：部署态服务端（127.0.0.1:18765）真实组合「S6 冒烟组合」draw 快照原文
    /// （POST /api/muse/draws 响应 comboSnapshot 的紧凑序列化即存储态 snapshotJson）。
    /// 守护「draw 快照六键恒写 + Jackson 键序/转义」与线上一致；组合结构变更需同步重新摘录。
    #[test]
    fn combo_snapshot_json_matches_live_server_golden() {
        let live = Combo {
            id: "887229c1-e13f-4b4e-ae3d-0c2e58936530".to_string(),
            name: "S6 冒烟组合".to_string(),
            description: Some("CLI S6 组合通道 parity 冒烟夹具（服务端+契约+CLI）".to_string()),
            status: "ENABLED".to_string(),
            slots: vec![
                ComboSlot {
                    slot_index: 0,
                    name: "主角".to_string(),
                    category_id: Some("character".to_string()),
                    tag_filter: None,
                    entry_ids: Vec::new(),
                    count: 2,
                },
                ComboSlot {
                    slot_index: 1,
                    name: "装备".to_string(),
                    category_id: None,
                    tag_filter: None,
                    entry_ids: vec!["term-weapon-146".to_string(), "term-weapon-147".to_string()],
                    count: 1,
                },
                ComboSlot {
                    slot_index: 2,
                    name: "加持".to_string(),
                    category_id: Some("character".to_string()),
                    tag_filter: Some(PreferenceTagRule {
                        include: vec!["习惯".to_string()],
                        exclude: vec![],
                    }),
                    entry_ids: Vec::new(),
                    count: 1,
                },
            ],
            created_at: None,
            updated_at: None,
        };
        assert_eq!(
            combo_snapshot_json(&live),
            concat!(
                "{\"id\":\"887229c1-e13f-4b4e-ae3d-0c2e58936530\",\"name\":\"S6 冒烟组合\",",
                "\"description\":\"CLI S6 组合通道 parity 冒烟夹具（服务端+契约+CLI）\",",
                "\"status\":\"ENABLED\",\"slots\":[",
                "{\"slotIndex\":0,\"name\":\"主角\",\"categoryId\":\"character\",\"tagFilter\":null,\"entryIds\":null,\"count\":2},",
                "{\"slotIndex\":1,\"name\":\"装备\",\"categoryId\":null,\"tagFilter\":null,",
                "\"entryIds\":[\"term-weapon-146\",\"term-weapon-147\"],\"count\":1},",
                "{\"slotIndex\":2,\"name\":\"加持\",\"categoryId\":\"character\",",
                "\"tagFilter\":{\"include\":[\"习惯\"]},\"entryIds\":null,\"count\":1}]}"
            )
        );
    }
    /// Jackson 转义边界：引号/反斜杠/控制字符转义，非 ASCII 原样。
    #[test]
    fn json_string_escapes_like_jackson() {
        assert_eq!(json_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(json_string("中文"), "\"中文\"");
        assert_eq!(json_string("a\nb"), "\"a\\nb\"");
        assert_eq!(json_string("a\u{1}b"), "\"a\\u0001b\"");
        assert_eq!(json_string_array(&["a".to_string(), "b".to_string()]), "[\"a\",\"b\"]");
    }

    /// 池装载优先级：entryIds 优先于分类池；tagFilter 按标签 ID 过滤（名称→ID 映射）。
    #[test]
    fn slot_pool_sources_and_tag_filter_by_tag_id() {
        let character = vec![material("c1", "character", &["金属", "重型"]), material("c2", "character", &["轻型"])];
        let weapon = vec![material("w1", "weapon", &["金属"])];
        let pool = pools(&[("character", character), ("weapon", weapon)]);
        let tag_index = TagIndex::new(&[
            Tag {
                id: "tag-metal".to_string(),
                name: "金属".to_string(),
                status: "ACTIVE".to_string(),
                merged_into: None,
                dimension: String::new(),
                created_at: None,
            },
            Tag {
                id: "tag-light".to_string(),
                name: "轻型".to_string(),
                status: "ACTIVE".to_string(),
                merged_into: None,
                dimension: String::new(),
                created_at: None,
            },
        ]);

        // entryIds 优先：即使给了 categoryId，也按显式词条取（且排序）。
        let mut entry_slot = slot(0, "槽", Some("weapon"), 1);
        entry_slot.entry_ids = vec!["c2".to_string(), "c1".to_string()];
        let picked = offline_combo_draw(&combo(vec![entry_slot]), &pool, &tag_index, 7).expect("entryIds 槽位可抽");
        // count=1 取 1 张；池按 ID 排序（c1 < c2），首张稳定为 c1。
        assert_eq!(picked.items.len(), 1);
        assert_eq!(picked.items[0].id, "c1");
        assert_eq!(picked.items[0].slot_name.as_deref(), Some("槽"));

        // include 命中（标签 ID）：仅 c1/w1 带「金属」。
        let mut include_slot = slot(0, "槽", Some("character"), 1);
        include_slot.tag_filter = Some(PreferenceTagRule {
            include: vec!["tag-metal".to_string()],
            exclude: vec![],
        });
        let picked = offline_combo_draw(&combo(vec![include_slot]), &pool, &tag_index, 7).expect("include 槽位可抽");
        assert_eq!(picked.items[0].id, "c1");

        // exclude 命中（标签 ID）：剔除带「金属」的，剩 c2。
        let mut exclude_slot = slot(0, "槽", Some("character"), 1);
        exclude_slot.tag_filter = Some(PreferenceTagRule {
            include: vec![],
            exclude: vec!["tag-metal".to_string()],
        });
        let picked = offline_combo_draw(&combo(vec![exclude_slot]), &pool, &tag_index, 7).expect("exclude 槽位可抽");
        assert_eq!(picked.items[0].id, "c2");
    }

    /// 池不足镜像服务端 400 文案；空槽位镜像「没有槽位」。
    #[test]
    fn slot_pool_too_small_and_no_slots_errors() {
        let pool = pools(&[("character", vec![material("c1", "character", &[])])]);
        let tag_index = TagIndex::new(&[]);
        let error = offline_combo_draw(&combo(vec![slot(0, "主角", Some("character"), 2)]), &pool, &tag_index, 1)
            .expect_err("池不足必须报错");
        assert_eq!(
            error,
            OfflineError::SlotPoolTooSmall { name: "主角".to_string(), size: 1, count: 2 }
        );
        assert_eq!(
            error.to_string(),
            "槽位「主角」仅有 1 个候选词条，无法无重复抽取 2 张；请调整槽位或补充词条"
        );
        let empty = Combo { slots: Vec::new(), ..combo(vec![]) };
        assert_eq!(
            offline_combo_draw(&empty, &pool, &tag_index, 1).unwrap_err().to_string(),
            "组合「组合甲」没有槽位"
        );
    }

    /// 确定性：同参两次抽取逐字节一致；不同种子槽位选取可不同（spot check 不漂移）。
    #[test]
    fn combo_draw_is_deterministic_for_same_seed() {
        let pool = pools(&[(
            "character",
            (0..10).map(|index| material(&format!("c{index:02}"), "character", &["金属"])).collect(),
        )]);
        let tag_index = TagIndex::new(&[]);
        let subject = combo(vec![slot(0, "槽", Some("character"), 3)]);
        let first = offline_combo_draw(&subject, &pool, &tag_index, 99).expect("可抽");
        let second = offline_combo_draw(&subject, &pool, &tag_index, 99).expect("可抽");
        assert_eq!(first, second);
        assert_eq!(first.items.len(), 3);
    }
}
