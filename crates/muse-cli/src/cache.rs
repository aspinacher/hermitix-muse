//! bootstrap 本地缓存：~/.muse/cache/bootstrap.json（分类目录 + 业务设置 + 可选启用池快照）。
//! categories/draw 读缓存（缺失自动拉取）；bootstrap 命令强制刷新。
//! 池快照（`bootstrap --with-pools`）：按分类分页拉取启用词条，供 `draw --offline` 本地抽卡。
//! 过期策略由环境变量 MUSE_CACHE_TTL_HOURS 驱动（未设 = 不自动过期），不在代码内置阈值。

use muse_core::{Bootstrap, Material};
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

#[derive(Debug, Clone)]
pub struct BootstrapCache {
    pub data: Bootstrap,
    /// 池快照（未跑过 --with-pools 时为 None；draw --offline 据此显式失败）。
    pub pools: Option<PoolsSnapshot>,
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
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PoolsSnapshotRaw {
            fetched_at: u64,
            pools: HashMap<String, Vec<Material>>,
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
        })
    }

    pub fn save(data: &Bootstrap) -> Result<(), UsageError> {
        Self::write(data, None)
    }

    /// 写缓存并附带池快照（`bootstrap --with-pools`）。
    pub fn save_with_pools(
        data: &Bootstrap,
        pools: HashMap<String, Vec<Material>>,
    ) -> Result<(), UsageError> {
        Self::write(data, Some(pools))
    }

    fn write(data: &Bootstrap, pools: Option<HashMap<String, Vec<Material>>>) -> Result<(), UsageError> {
        let dir = cache_dir();
        fs::create_dir_all(&dir)
            .map_err(|error| UsageError(format!("创建缓存目录失败（{}）：{error}", dir.display())))?;
        let mut payload = serde_json::json!({ "data": data, "fetchedAt": now_secs() });
        if let Some(pools) = pools {
            payload["pools"] = serde_json::json!({ "fetchedAt": now_secs(), "pools": pools });
        }
        fs::write(cache_path(), serde_json::to_string_pretty(&payload).unwrap_or_default())
            .map_err(|error| UsageError(format!("写缓存失败：{error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::{Bootstrap, Category, Material};
    use std::collections::HashMap;

    /// 缓存测试均改进程级环境变量 MUSE_CACHE_DIR（std::env 跨线程共享）：
    /// cargo test 默认多线程并行，无锁时两个测试互相清掉对方的目录导致读回失败。
    /// 本锁令其串行（ poisoned 亦继续，避免一测试 panic 连锁另一测试挂起）。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn locked_env_guard() -> std::sync::MutexGuard<'static, ()> {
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

    /// 池快照 round-trip（S3）：save_with_pools 的 `pools.fetchedAt`/`pools` 键名与 load 对齐；
    /// 无快照的旧缓存结构（pools 缺省）亦兼容读回。
    #[test]
    fn pools_snapshot_round_trips_and_old_cache_still_loads() {
        let _guard = locked_env_guard();
        let dir = std::env::temp_dir().join(format!("muse-cli-pools-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        std::env::set_var("MUSE_CACHE_DIR", &dir);
        let data = sample_bootstrap();
        let pools = HashMap::from([(
            "plant".to_string(),
            vec![sample_material("mp1"), sample_material("mp2")],
        )]);
        BootstrapCache::save_with_pools(&data, pools.clone()).expect("带池写入");
        let loaded = BootstrapCache::load().expect("缓存必须可读回");
        assert_eq!(loaded.data, data);
        let snapshot = loaded.pools.expect("池快照必须读回");
        assert_eq!(snapshot.pools.get("plant").map(Vec::len), Some(2));
        assert_eq!(snapshot.pools["plant"][0].id, "mp1");
        assert_eq!(snapshot.pools["plant"][1].updated_at.as_deref(), Some("2026-01-01T00:00:01"));

        // 旧结构（无 pools 键）兼容：load 的 pools = None，draw --offline 据此显式失败。
        BootstrapCache::save(&data).expect("无池写入");
        let legacy = BootstrapCache::load().expect("旧结构缓存必须可读回");
        assert!(legacy.pools.is_none(), "无快照缓存读回 pools=None");
        std::env::remove_var("MUSE_CACHE_DIR");
        let _ = fs::remove_dir_all(&dir);
    }
}