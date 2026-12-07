//! 标签筛选通道（CLI S7）：抽卡 `--tags` 的 Rust 移植与服务端等价实现。
//!
//! 与服务端 `MuseService.resolveTagFilterGroups` + `applyTagFilter`（V11）逐字节对齐：
//! 1. 装载不消耗随机数（复现语义不受影响）：筛选只裁剪候选池，不改动抽取流；
//! 2. 每个筛选**名称** → 归一 id 组（存活标签 + 沿合并链最终指向它的全部历史 id）——
//!    关联行不物理迁移，筛选新名必须命中已合并旧名的存量词条，故按「整组 id」查关联取并集；
//! 3. 组间 AND（多标签取交集）；空交集明确报错，不静默回全池（`TagNoIntersection`）；
//! 4. 名称同名去重（忽略大小写、保序）；缺失 / 停用 / 合并链异常分别报可读错误。
//!
//! 覆盖范围：分类通道与目的通道（服务端同口径）。

use crate::{Material, Tag};
use std::collections::{HashMap, HashSet};



/// 合并链最大跳数（服务端 `hops > 8` 截断，环路由跳数上限自然不匹配）。
const MAX_MERGE_HOPS: usize = 8;

/// 标签筛选解析：名称序列 → 归一 id 组序列（组序 = 名称首现序，组间 AND）。
///
/// 镜像服务端 `resolveTagFilterGroups`：
/// - `max_count <= 0` → `TagFilterDisabled`（「标签筛选未启用」；`draw.tags.max.count` 为 0 时禁用）；
/// - 原始（清洗后）名称数 > `max_count` → `TagFilterTooMany`（服务端按**原始 size** 判定，去重前）；
/// - 名称按 `trim + 忽略大小写` 去重保序；
/// - 每名称：查表（`TagIndex` 名称→ID）→ 缺失 `TagNotFound`；
///   MERGED 沿链归一到存活标签（跳数 > 8 或断链 → `TagMergeChainBroken` / `TagMergeTargetMissing`）；
///   终点 DISABLED → `TagDisabled`（服务端口径：只有归一后的终点参与匹配）；
/// - 归一 id 组 = 终点标签 id + 全部沿链最终指向它的历史 id。
pub fn resolve_tag_groups(
    names: &[String],
    index: &TagIndex,
    max_count: i64,
) -> Result<Vec<HashSet<String>>, super::OfflineError> {
    use super::OfflineError;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    if max_count <= 0 {
        return Err(OfflineError::TagFilterDisabled);
    }
    if names.len() as i64 > max_count {
        return Err(OfflineError::TagFilterTooMany { max: max_count });
    }
    // 同名去重（忽略大小写、保序）——服务端 seen.add(name.toLowerCase())
    let mut seen: HashSet<String> = HashSet::new();
    let mut ordered: Vec<&str> = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        if seen.insert(name.to_lowercase()) {
            ordered.push(name);
        }
    }
    if ordered.is_empty() {
        return Ok(Vec::new());
    }
    let mut groups = Vec::with_capacity(ordered.len());
    for name in ordered {
        groups.push(alias_group(name, index)?);
    }
    Ok(groups)
}

/// 单名称归一 id 组：沿合并链归一到存活标签，汇入全部指向它的历史 id。
fn alias_group(name: &str, index: &TagIndex) -> Result<HashSet<String>, super::OfflineError> {
    use super::OfflineError;
    let start_id = index
        .id_of(name)
        .ok_or_else(|| OfflineError::TagNotFound { name: name.to_string() })?
        .to_string();
    let mut cursor = start_id.clone();
    let mut hops = 0usize;
    loop {
        let status = index
            .status_of(&cursor)
            .ok_or_else(|| OfflineError::TagNotFound { name: name.to_string() })?;
        match status.status.as_str() {
            "MERGED" => {
                hops += 1;
                if hops > MAX_MERGE_HOPS {
                    return Err(OfflineError::TagMergeChainBroken { name: name.to_string() });
                }
                let next = status
                    .merged_into
                    .clone()
                    .ok_or_else(|| OfflineError::TagMergeChainBroken { name: name.to_string() })?;
                if index.status_of(&next).is_none() {
                    return Err(OfflineError::TagMergeTargetMissing { name: name.to_string() });
                }
                cursor = next;
            }
            "DISABLED" => return Err(OfflineError::TagDisabled { name: name.to_string() }),
            _ => break,
        }
    }
    // 别名汇入：终点 id + 全部沿链最终指向它的历史 id（服务端对 all 的全表链扫描同语义）。
    let mut alias = HashSet::new();
    alias.insert(cursor.clone());
    for (candidate_id, _status) in index.entries() {
        if candidate_id == cursor {
            continue;
        }
        let mut walker = candidate_id.to_string();
        let mut chain = 0usize;
        while chain <= MAX_MERGE_HOPS {
            let Some(row) = index.status_of(&walker) else { break };
            if row.status != "MERGED" {
                break;
            }
            let Some(next) = row.merged_into.clone() else { break };
            walker = next;
            chain += 1;
        }
        if walker == cursor {
            alias.insert(candidate_id.to_string());
        }
    }
    Ok(alias)
}

/// 标签筛选应用：按归一 id 组对候选池取交集（组内并集、组间交集），空交集明确报错。
///
/// 镜像服务端 `applyTagFilter`：每组「关联行含该组任一 id」取并集，组间 retainAll；
/// 空交集抛 `TagNoIntersection`（服务端文案「分类「label」与所选标签没有交集：请调整标签或换用抽卡目的」）。
/// `label` 为分类展示名（错误信息用）；返回裁剪后的新池（顺序保持）。
pub fn apply_tag_filter(
    pool: &[Material],
    groups: &[HashSet<String>],
    label: &str,
    index: &TagIndex,
) -> Result<Vec<Material>, super::OfflineError> {
    use super::OfflineError;
    if groups.is_empty() {
        return Ok(pool.to_vec());
    }
    let mut linked: Option<HashSet<&str>> = None;
    for group in groups {
        let hits: HashSet<&str> = pool
            .iter()
            .filter(|item| {
                let ids = index.material_tag_ids(item);
                ids.iter().any(|id| group.contains(id.as_str()))
            })
            .map(|item| item.id.as_str())
            .collect();
        linked = Some(match linked {
            None => hits,
            Some(previous) => previous.intersection(&hits).copied().collect(),
        });
        if linked.as_ref().is_some_and(|set| set.is_empty()) {
            break;
        }
    }
    match linked {
        Some(keep) if !keep.is_empty() => {
            Ok(pool.iter().filter(|item| keep.contains(item.id.as_str())).cloned().collect())
        }
        _ => Err(OfflineError::TagNoIntersection { label: label.to_string() }),
    }
}

/// 供 `alias_group` 遍历全部标签行（名称去重后的全表口径，顺序无关——集合语义）。
impl TagIndex {
    /// (id, status) 全表迭代（服务端 `mapper.list(limit)` 的离线同构；快照即同源）。
    pub fn entries(&self) -> impl Iterator<Item = (&str, &TagStatus)> {
        self.by_id.iter().map(|(id, status)| (id.as_str(), status))
    }
}

/// 标签筛选解析结果（CLI 预检与装载共用）：组序列 + 生效名称（去重保序，供渲染归因）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFilter {
    /// 归一 id 组（组间 AND）；空 = 不筛选。
    pub groups: Vec<HashSet<String>>,
    /// 生效筛选名称（trim + 忽略大小写去重保序）。
    pub names: Vec<String>,
}

/// 解析 + 应用的一步式封装（CLI 离线 draw 用）：名称 → 组，并对每个分类池应用。
///
/// 标签索引（S7/S6 共用）：服务端融合标签维度与合并链后统一下发，
/// 故 name → id 是函数；`by_id` 额外承载 status/mergedInto，供合并链归一口径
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

pub fn resolve_tag_filter(
    names: &[String],
    index: &TagIndex,
    max_count: i64,
) -> Result<TagFilter, super::OfflineError> {
    let groups = resolve_tag_groups(names, index, max_count)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut ordered = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        if seen.insert(name.to_lowercase()) {
            ordered.push(name.to_string());
        }
    }
    Ok(TagFilter { groups, names: ordered })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Material, Tag};

    fn tag(id: &str, name: &str, status: &str, merged_into: Option<&str>) -> Tag {
        Tag {
            id: id.to_string(),
            name: name.to_string(),
            status: status.to_string(),
            merged_into: merged_into.map(str::to_string),
            dimension: String::new(),
            created_at: None,
        }
    }

    fn material(id: &str, tags: &[&str]) -> Material {
        Material {
            id: id.to_string(),
            category: "character".to_string(),
            name: format!("n-{id}"),
            summary: format!("s-{id}"),
            source: "fixture".to_string(),
            source_url: None,
            tags: tags.iter().map(|t| t.to_string()).collect(),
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
            updated_at: None,
        }
    }

    fn index(tags: &[Tag]) -> TagIndex {
        TagIndex::new(tags)
    }

    #[test]
    fn resolve_rejects_disabled_filter_and_overflow() {
        let idx = index(&[tag("t1", "习惯", "ACTIVE", None)]);
        assert_eq!(
            resolve_tag_groups(&["习惯".to_string()], &idx, 0).unwrap_err().to_string(),
            "标签筛选未启用"
        );
        assert_eq!(
            resolve_tag_groups(&["a".to_string(), "b".to_string(), "c".to_string()], &idx, 2)
                .unwrap_err()
                .to_string(),
            "标签筛选最多 2 个"
        );
    }

    #[test]
    fn resolve_rejects_unknown_and_disabled_tags() {
        let idx = index(&[tag("t1", "习惯", "ACTIVE", None), tag("t2", "旧名", "DISABLED", None)]);
        assert_eq!(
            resolve_tag_groups(&["不存在".to_string()], &idx, 5).unwrap_err().to_string(),
            "标签不存在: 不存在"
        );
        assert_eq!(
            resolve_tag_groups(&["旧名".to_string()], &idx, 5).unwrap_err().to_string(),
            "标签已停用: 旧名"
        );
    }

    /// 合并链归一：筛选新名命中旧名存量词条（别名含历史 id；MERGED 终点若停用则拒绝）。
    #[test]
    fn merge_chain_normalizes_alias_group() {
        let idx = index(&[
            tag("new", "新名", "ACTIVE", None),
            tag("old-a", "旧名A", "MERGED", Some("new")),
            tag("old-b", "旧名B", "MERGED", Some("old-a")),
        ]);
        let groups = resolve_tag_groups(&["新名".to_string()], &idx, 5).expect("新名可解析");
        assert_eq!(groups.len(), 1);
        let alias = &groups[0];
        assert!(alias.contains("new") && alias.contains("old-a") && alias.contains("old-b"));
        // 池内带旧名标签的词条同样命中（关联行不物理迁移）
        let pool = vec![material("m1", &["旧名A"]), material("m2", &["无关"])];
        let kept = apply_tag_filter(&pool, &groups, "虚构人物", &idx).expect("有交集");
        assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["m1"]);
        // 合并链终点停用 → 拒绝
        let broken = index(&[
            tag("new", "新名", "DISABLED", None),
            tag("old-a", "旧名A", "MERGED", Some("new")),
        ]);
        assert_eq!(
            resolve_tag_groups(&["新名".to_string()], &broken, 5).unwrap_err().to_string(),
            "标签已停用: 新名"
        );
        // 断链 → 合并链异常
        let dangling = index(&[tag("old-a", "旧名A", "MERGED", Some("missing"))]);
        assert_eq!(
            resolve_tag_groups(&["旧名A".to_string()], &dangling, 5).unwrap_err().to_string(),
            "标签合并目标缺失: 旧名A"
        );
    }

    /// 组内并集、组间交集、空交集明确报错（服务端文案逐字节）。
    #[test]
    fn apply_filter_intersects_groups_and_rejects_empty() {
        let idx = index(&[tag("ta", "甲", "ACTIVE", None), tag("tb", "乙", "ACTIVE", None)]);
        let pool = vec![
            material("m1", &["甲"]),
            material("m2", &["甲", "乙"]),
            material("m3", &["乙"]),
            material("m4", &["丙"]),
        ];
        // 单组：并集
        let one = resolve_tag_groups(&["甲".to_string()], &idx, 5).unwrap();
        let kept = apply_tag_filter(&pool, &one, "虚构人物", &idx).unwrap();
        assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["m1", "m2"]);
        // 双组：交集
        let two = resolve_tag_groups(&["甲".to_string(), "乙".to_string()], &idx, 5).unwrap();
        let kept = apply_tag_filter(&pool, &two, "虚构人物", &idx).unwrap();
        assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["m2"]);
        // 空交集
        let none = resolve_tag_groups(&["甲".to_string(), "丙".to_string()], &idx, 5);
        // 「丙」未注册 → TagNotFound（服务端同：按名称解析，未注册直接拒绝）
        assert_eq!(none.unwrap_err().to_string(), "标签不存在: 丙");
        let empty = vec![HashSet::from(["甲".to_string()]), HashSet::from(["zzz".to_string()])];
        assert_eq!(
            apply_tag_filter(&pool, &empty, "虚构人物", &idx).unwrap_err().to_string(),
            "分类「虚构人物」与所选标签没有交集：请调整标签或换用抽卡目的"
        );
    }

    /// 同名去重（忽略大小写、保序）与空名单 = 不筛选。
    #[test]
    fn dedup_case_insensitive_and_empty_means_no_filter() {
        let idx = index(&[tag("ta", "甲", "ACTIVE", None)]);
        let groups = resolve_tag_groups(&["甲".to_string(), " 甲 ".to_string(), "甲 ".to_string()], &idx, 5).unwrap();
        assert_eq!(groups.len(), 1);
        let filter = resolve_tag_filter(&["甲".to_string(), "甲".to_string()], &idx, 5).unwrap();
        assert_eq!(filter.names, vec!["甲".to_string()]);
        assert_eq!(filter.groups.len(), 1);
        let none = resolve_tag_groups(&[], &idx, 5).unwrap();
        assert!(none.is_empty());
        let blanks = resolve_tag_groups(&["  ".to_string()], &idx, 5).unwrap();
        assert!(blanks.is_empty());
    }
}
