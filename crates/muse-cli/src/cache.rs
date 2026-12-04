//! bootstrap 本地缓存：~/.muse/cache/bootstrap.json（分类目录 + 业务设置）。
//! categories/draw 读缓存（缺失自动拉取）；bootstrap 命令强制刷新。
//! 过期策略由环境变量 MUSE_CACHE_TTL_HOURS 驱动（未设 = 不自动过期），不在代码内置阈值。

use muse_core::Bootstrap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::UsageError;

#[derive(Debug, Clone)]
pub struct BootstrapCache {
    pub data: Bootstrap,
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
        })
    }

    pub fn save(data: &Bootstrap) -> Result<(), UsageError> {
        let dir = cache_dir();
        fs::create_dir_all(&dir)
            .map_err(|error| UsageError(format!("创建缓存目录失败（{}）：{error}", dir.display())))?;
        let payload = serde_json::json!({ "data": data, "fetchedAt": now_secs() });
        fs::write(cache_path(), serde_json::to_string_pretty(&payload).unwrap_or_default())
            .map_err(|error| UsageError(format!("写缓存失败：{error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::{Bootstrap, Category};
    use std::collections::HashMap;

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

    /// 回归：save 的 `fetchedAt` 键名与 load 的 Wrapper 反序列化必须一致
    /// （曾因缺 rename 导致解析失败、缓存静默不命中，每次命令都重复拉 bootstrap）。
    #[test]
    fn saved_cache_is_read_back_with_matching_keys() {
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
}