//! bootstrap 本地缓存：~/.muse/cache/bootstrap.json（分类目录 + 业务设置 + 可选启用池快照 +
//! 可选偏好快照 + 可选目的快照 + 可选组合快照 + 可选标签快照）。
//! categories/draw 读缓存（缺失自动拉取）；bootstrap 命令强制刷新。
//! 池快照（`bootstrap --with-pools`）：按分类分页拉取启用词条，供 `draw --offline` 本地抽卡。
//! 偏好快照（`bootstrap --with-pools` 同拉）：全量偏好列表（含目的桶），供离线偏好链按目的 scope 装载。
//! 目的快照（`bootstrap --with-pools` 同拉）：目的定义与词条 ID 序列，供 `draw --offline --purpose` 本地组装池。
//! 组合快照（`bootstrap --with-pools` 同拉，S6）：组合定义与槽位配方，供 `draw --offline --combo` 本地按槽抽卡。
//! 标签快照（`bootstrap --with-pools` 同拉，S6）：结构化标签字典（名称 → ID），组合槽位 tagFilter 按标签
//! ID 匹配，而池快照词条的 tags 是名称串，离线侧必须做名称 → ID 映射（见 muse-core offline/combo.rs TagIndex）。
//! 过期策略由环境变量 MUSE_CACHE_TTL_HOURS 驱动（未设 = 不自动过期），不在代码内置阈值。

use muse_core::offline::prefs::PreferenceRow;
use muse_core::{Bootstrap, Combo, Material, Purpose, Tag};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::UsageError;

/// 池快照：一次 `bootstrap --with-pools` 拉取的按分类启用池（含拉取时间戳）。
#[derive(Debug, Clone)]
pub struct PoolsSnapshot {
    pub fetched_at: u64,
    /// 分类 id → 启用词条全量（分页拉齐后的并集）。
    pub pools: HashMap<String, Vec<Material>>,
}

/// 偏好快照：全量偏好（API 列表，含目的桶与全局桶）；启用过滤与 scope 装载在离线抽卡时
/// 按 `narrow_preferences` 执行（与服务端 draw 默认装载同口径）。
#[derive(Debug, Clone)]
pub struct PreferencesSnapshot {
    pub fetched_at: u64,
    pub rows: Vec<PreferenceRow>,
}

/// 目的快照（S5）：目的定义 + 词条 ID 序列（API 顺序 = sort_order, material_id）；
/// 离线目的抽卡据此反查分类、按首现顺序组装池（与服务端 purposePool LinkedHashMap 同口径）。
#[derive(Debug, Clone)]
pub struct PurposesSnapshot {
    pub fetched_at: u64,
    pub purposes: Vec<Purpose>,
}

/// 组合快照（S6）：组合定义 + 槽位配方（含 categoryId/tagFilter/entryIds/count，API 顺序 = slot_index）；
/// 离线组合抽卡据此装载槽位候选池、派生 slot_seed 并生成组合快照 JSON 与组合指纹。
#[derive(Debug, Clone)]
pub struct CombosSnapshot {
    pub fetched_at: u64,
    pub combos: Vec<Combo>,
}

/// 标签快照（S6）：结构化标签字典（含 MERGED/DISABLED 行）；组合槽位 tagFilter 的
/// include/exclude 存的是标签 **ID**，而池快照词条的 tags 是**名称**串，故离线侧
/// 以此构建名称 → ID 索引（`muse_core::offline::combo::TagIndex`）。
#[derive(Debug, Clone)]
pub struct TagsSnapshot {
    pub fetched_at: u64,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone)]
pub struct BootstrapCache {
    pub data: Bootstrap,
    /// 池快照（未跑过 --with-pools 时为 None；draw --offline 据此显式失败）。
    pub pools: Option<PoolsSnapshot>,
    /// 偏好快照（未跑过 --with-pools 或旧结构缓存时为 None；离线偏好抽卡据此显式失败）。
    pub preferences: Option<PreferencesSnapshot>,
    /// 目的快照（未跑过 --with-pools 或旧结构缓存时为 None；draw --offline --purpose 据此显式失败）。
    pub purposes: Option<PurposesSnapshot>,
    /// 组合快照（未跑过 --with-pools 或旧结构缓存时为 None；draw --offline --combo 据此显式失败）。
    pub combos: Option<CombosSnapshot>,
    /// 标签快照（未跑过 --with-pools 或旧结构缓存时为 None；draw --offline --combo 据此显式失败）。
    pub tags: Option<TagsSnapshot>,
}

fn cache_dir() -> PathBuf {
    // MUSE_CACHE_DIR 覆盖（测试隔离；缺省 ~/.muse/cache）
    if let Some(dir) = std::env::var_os("MUSE_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".muse").join("cache")
}

fn cache_path() -> PathBuf {
    cache_dir().join("bootstrap.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

impl BootstrapCache {
    /// 读缓存；文件缺失/损坏/过期返回 None（调用方回退到服务端拉取）。
    pub fn load() -> Option<BootstrapCache> {
        let path = cache_path();
        let text = fs::read_to_string(&path).ok()?;
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wrapper {
            data: Bootstrap,
            fetched_at: u64,
            #[serde(default)]
            pools: Option<PoolsSnapshotRaw>,
            #[serde(default)]
            preferences: Option<PreferencesSnapshotRaw>,
            #[serde(default)]
            purposes: Option<PurposesSnapshotRaw>,
            #[serde(default)]
            combos: Option<CombosSnapshotRaw>,
            #[serde(default)]
            tags: Option<TagsSnapshotRaw>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PoolsSnapshotRaw {
            fetched_at: u64,
            pools: HashMap<String, Vec<Material>>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PreferencesSnapshotRaw {
            fetched_at: u64,
            rows: Vec<PreferenceRow>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PurposesSnapshotRaw {
            fetched_at: u64,
            purposes: Vec<Purpose>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CombosSnapshotRaw {
            fetched_at: u64,
            combos: Vec<Combo>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct TagsSnapshotRaw {
            fetched_at: u64,
            tags: Vec<Tag>,
        }
        let parsed: Wrapper = serde_json::from_str(&text).ok()?;
        if let Some(hours) = std::env::var("MUSE_CACHE_TTL_HOURS").ok().and_then(|v| v.parse::<u64>().ok()) {
            let ttl = Duration::from_secs(hours.saturating_mul(3600));
            if now_secs().saturating_sub(parsed.fetched_at) > ttl.as_secs() {
                return None;
            }
        }
        Some(BootstrapCache {
            data: parsed.data,
            pools: parsed.pools.map(|raw| PoolsSnapshot {
                fetched_at: raw.fetched_at,
                pools: raw.pools,
            }),
            preferences: parsed.preferences.map(|raw| PreferencesSnapshot {
                fetched_at: raw.fetched_at,
                rows: raw.rows,
            }),
            purposes: parsed.purposes.map(|raw| PurposesSnapshot {
                fetched_at: raw.fetched_at,
                purposes: raw.purposes,
            }),
            combos: parsed.combos.map(|raw| CombosSnapshot {
                fetched_at: raw.fetched_at,
                combos: raw.combos,
            }),
            tags: parsed.tags.map(|raw| TagsSnapshot {
                fetched_at: raw.fetched_at,
                tags: raw.tags,
            }),
        })
    }

    pub fn save(data: &Bootstrap) -> Result<(), UsageError> {
        Self::write(data, None, None, None, None, None)
    }

    /// 写缓存并附带池/偏好/目的/组合/标签五类快照（`bootstrap --with-pools`，S6 起全量同拉）。
    pub fn save_with_snapshots(
        data: &Bootstrap,
        pools: HashMap<String, Vec<Material>>,
        preferences: Vec<PreferenceRow>,
        purposes: Vec<Purpose>,
        combos: Vec<Combo>,
        tags: Vec<Tag>,
    ) -> Result<(), UsageError> {
        Self::write(
            data,
            Some(pools),
            Some(preferences),
            Some(purposes),
            Some(combos),
            Some(tags),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn write(
        data: &Bootstrap,
        pools: Option<HashMap<String, Vec<Material>>>,
        preferences: Option<Vec<PreferenceRow>>,
        purposes: Option<Vec<Purpose>>,
        combos: Option<Vec<Combo>>,
        tags: Option<Vec<Tag>>,
    ) -> Result<(), UsageError> {
        let dir = cache_dir();
        fs::create_dir_all(&dir)
            .map_err(|error| UsageError(format!("创建缓存目录失败（{}）：{error}", dir.display())))?;
        let mut payload = serde_json::json!({ "data": data, "fetchedAt": now_secs() });
        if let Some(pools) = pools {
            payload["pools"] = serde_json::json!({ "fetchedAt": now_secs(), "pools": pools });
        }
        if let Some(rows) = preferences {
            payload["preferences"] = serde_json::json!({ "fetchedAt": now_secs(), "rows": rows });
        }
        if let Some(purposes) = purposes {
            payload["purposes"] = serde_json::json!({ "fetchedAt": now_secs(), "purposes": purposes });
        }
        if let Some(combos) = combos {
            payload["combos"] = serde_json::json!({ "fetchedAt": now_secs(), "combos": combos });
        }
        if let Some(tags) = tags {
            payload["tags"] = serde_json::json!({ "fetchedAt": now_secs(), "tags": tags });
        }
        fs::write(cache_path(), serde_json::to_string_pretty(&payload).unwrap_or_default())
            .map_err(|error| UsageError(format!("写缓存失败：{error}")))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use muse_core::{Bootstrap, Category, ComboSlot, Material, Purpose};
    use std::collections::HashMap;

    /// 缓存测试均改进程级环境变量 MUSE_CACHE_DIR（std::env 跨线程共享）：
    /// cargo test 默认多线程并行，无锁时两个测试互相清掉对方的目录导致读回失败。
    /// 本锁令其串行（ poisoned 亦继续，避免一测试 panic 连锁另一测试挂起）。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// 跨模块（src/tests.rs 组合通道用例）共用的环境变量串行化入口。
    pub(crate) fn locked_env_guard() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn sample_bootstrap() -> Bootstrap {
        Bootstrap {
            categories: vec![Category {
                id: "plant".into(),
                label: "植物".into(),
                description: String::new(),
                icon: String::new(),
                query: String::new(),
                cached_count: 0,
                builtin_count: 0,
                content_kind: "real".into(),
            }],
            category_fields: Vec::new(),
            settings: HashMap::from([("draw.count.max".to_string(), 20)]),
            tag_dimensions: HashMap::new(),
        }
    }

    fn sample_material(id: &str) -> Material {
        Material {
            id: id.into(),
            category: "plant".into(),
            name: format!("样本-{id}"),
            summary: "摘要".into(),
            source: "builtin".into(),
            source_url: None,
            tags: vec!["标签".into()],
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
            updated_at: Some("2026-01-01T00:00:01".into()),
        }
    }

    fn sample_preference_row(id: &str) -> PreferenceRow {
        PreferenceRow {
            id: id.into(),
            purpose_id: "*".into(),
            name: format!("偏好-{id}"),
            scope: "global".into(),
            category: None,
            mode: "weight".into(),
            selector: Some(muse_core::offline::prefs::PreferenceSelector {
                entry_ids: None,
                tag_rule: Some(muse_core::offline::prefs::PreferenceTagRule {
                    include: Some(vec!["标签".into()]),
                    exclude: None,
                }),
            }),
            params: Some(muse_core::offline::prefs::PreferenceParams {
                strict: None,
                combine: None,
                boost: Some(2.0),
                decay: Some(0.5),
                cap: None,
            }),
            enabled: true,
            priority: 0,
            created_at: Some("2026-01-01T00:00:00".into()),
        }
    }

    fn sample_combo(id: &str) -> Combo {
        Combo {
            id: id.into(),
            name: format!("组合-{id}"),
            description: None,
            status: "ENABLED".into(),
            slots: vec![ComboSlot {
                slot_index: 0,
                name: "主角".into(),
                category_id: Some("plant".into()),
                tag_filter: None,
                entry_ids: Vec::new(),
                count: 1,
            }],
            created_at: Some("2026-01-01T00:00:00".into()),
            updated_at: None,
        }
    }

    fn sample_tag(name: &str) -> Tag {
        Tag {
            id: format!("tag-{name}"),
            name: name.into(),
            status: "ENABLED".into(),
            merged_into: None,
            dimension: "主题".into(),
            created_at: None,
        }
    }

    fn sample_purpose(id: &str) -> Purpose {
        Purpose {
            id: id.into(),
            project_id: Some("project-1".into()),
            name: format!("目的-{id}"),
            description: None,
            enabled: true,
            term_ids: vec!["mp1".into(), "mp2".into()],
            created_at: Some("2026-01-01T00:00:00".into()),
            updated_at: None,
        }
    }

    /// 回归：save 的 `fetchedAt` 键名与 load 的 Wrapper 反序列化必须一致
    /// （曾因缺 rename 导致解析失败、缓存静默不命中，每次命令都重复拉 bootstrap）。
    #[test]
    fn saved_cache_is_read_back_with_matching_keys() {
        let _guard = locked_env_guard();
        let dir = std::env::temp_dir().join(format!("muse-cli-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MUSE_CACHE_DIR", &dir);
        let data = sample_bootstrap();
        BootstrapCache::save(&data).expect("缓存写入");
        let loaded = BootstrapCache::load().expect("缓存必须可读回");
        assert_eq!(loaded.data, data);
        std::env::remove_var("MUSE_CACHE_DIR");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 池 + 偏好 + 目的 + 组合 + 标签五类快照 round-trip（S5/S6）：save_with_snapshots 的键名与
    /// load 对齐；无快照的旧缓存结构（各键缺省）亦兼容读回（缺 combos/tags 键 → None）。
    #[test]
    fn snapshots_round_trip_and_old_cache_still_loads() {
        let _guard = locked_env_guard();
        let dir = std::env::temp_dir().join(format!("muse-cli-pools-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MUSE_CACHE_DIR", &dir);
        let data = sample_bootstrap();
        let pools = HashMap::from([(
            "plant".to_string(),
            vec![sample_material("mp1"), sample_material("mp2")],
        )]);
        let preferences = vec![sample_preference_row("pref-1"), sample_preference_row("pref-2")];
        let purposes = vec![sample_purpose("purpose-1")];
        let combos = vec![sample_combo("combo-1")];
        let tags = vec![sample_tag("标签"), sample_tag("主题")];
        BootstrapCache::save_with_snapshots(
            &data,
            pools.clone(),
            preferences.clone(),
            purposes.clone(),
            combos.clone(),
            tags.clone(),
        )
        .expect("带快照写入");
        let loaded = BootstrapCache::load().expect("缓存必须可读回");
        assert_eq!(loaded.data, data);
        let snapshot = loaded.pools.expect("池快照必须读回");
        assert_eq!(snapshot.pools.get("plant").map(Vec::len), Some(2));
        assert_eq!(snapshot.pools["plant"][0].id, "mp1");
        assert_eq!(snapshot.pools["plant"][1].updated_at.as_deref(), Some("2026-01-01T00:00:01"));
        let prefs = loaded.preferences.expect("偏好快照必须读回");
        assert_eq!(prefs.rows.len(), 2);
        assert_eq!(prefs.rows[0].id, "pref-1");
        assert_eq!(prefs.rows[1].mode, "weight");
        let purpose_snapshot = loaded.purposes.expect("目的快照必须读回");
        assert_eq!(purpose_snapshot.purposes.len(), 1);
        assert_eq!(purpose_snapshot.purposes[0].id, "purpose-1");
        assert_eq!(purpose_snapshot.purposes[0].term_ids, vec!["mp1", "mp2"]);
        let combo_snapshot = loaded.combos.expect("组合快照必须读回");
        assert_eq!(combo_snapshot.combos.len(), 1);
        assert_eq!(combo_snapshot.combos[0].id, "combo-1");
        assert_eq!(combo_snapshot.combos[0].slots[0].name, "主角");
        assert_eq!(combo_snapshot.combos[0].slots[0].category_id.as_deref(), Some("plant"));
        let tag_snapshot = loaded.tags.expect("标签快照必须读回");
        assert_eq!(tag_snapshot.tags.len(), 2);
        assert_eq!(tag_snapshot.tags[0].name, "标签");
        assert_eq!(tag_snapshot.tags[0].id, "tag-标签");
        assert_eq!(tag_snapshot.tags[1].dimension, "主题");

        // 旧结构（无 pools/preferences/purposes/combos/tags 键）兼容：读回均为 None，
        // draw --offline 各通道据此显式失败并引导 --with-pools。
        BootstrapCache::save(&data).expect("无快照写入");
        let legacy = BootstrapCache::load().expect("旧结构缓存必须可读回");
        assert!(legacy.pools.is_none(), "无快照缓存读回 pools=None");
        assert!(legacy.preferences.is_none(), "无快照缓存读回 preferences=None");
        assert!(legacy.purposes.is_none(), "无快照缓存读回 purposes=None");
        assert!(legacy.combos.is_none(), "无快照缓存读回 combos=None（旧缓存缺 combos 键兼容）");
        assert!(legacy.tags.is_none(), "无快照缓存读回 tags=None（旧缓存缺 tags 键兼容）");
        std::env::remove_var("MUSE_CACHE_DIR");
        let _ = fs::remove_dir_all(&dir);
    }
}