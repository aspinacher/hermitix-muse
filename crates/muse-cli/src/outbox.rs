//! 离线写队列（outbox）与同步（2026-12-09 第十二批）。
//!
//! 成熟实践依据（联网调研 8 个来源）：
//!   * **Outbox 模式**（PowerSync）：写操作先落本地持久队列，后台按 **FIFO** 逐条推服务端，
//!     **服务端确认后才移除**；要区分**永久错误**（→ 死信，不阻塞队列）与**瞬时错误**（→ 保留重试）；
//!     队列中的未上传变更不得被新同步覆盖。
//!   * **幂等键**（Filmo / monday / Corsa）：每次**业务操作**生成一个稳定 id，重试复用同一 id，
//!     不可在重试循环里重新生成；id 随操作一起持久化（进程崩溃后下次必须复用同一 id）。
//!   * **自然幂等**（PowerSync 的 PUT/DELETE 语义）：删除已不存在的行是 no-op；
//!     PUT 同值覆盖不产生重复 ⇒ 无需服务端额外去重表。
//!   * **顺序敏感**：create 与 update 同一行若顺序错，结果就错 ⇒ 队列严格 FIFO。
//!   * **毒丸操作不可为疏通队列而丢弃**：应隔离并保留可见，交由用户处理。
//!
//! 本项目的取舍：**只把天然幂等的「设值型」写操作纳入队列**——
//! 收藏开关（PATCH favorite 设值）与抽卡备注（PATCH note 设值）。
//! 新建词条（服务端按同名查重，重放会得到 4xx）**不入队**，避免用错误消息匹配来猜「是否已同步」。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 队列条目状态：pending = 待推送；failed = **永久错误**（已隔离，保留可见，不阻塞后续条目）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryState {
    Pending,
    Failed,
}

/// 队列条目：一次业务操作。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    /// 稳定操作 id（客户端生成一次，重试复用）——幂等与追溯的凭据。
    pub operation_id: String,
    /// 操作类型：favorite-toggle / history-note。
    pub kind: String,
    /// 操作参数（JSON）。
    pub payload: serde_json::Value,
    /// 当前状态。
    pub state: EntryState,
    /// 已尝试次数。
    pub attempts: u32,
    /// 最近一次失败原因（永久错误时保留，供用户判断与修正）。
    pub last_error: Option<String>,
}

/// 离线写队列（持久化到磁盘，进程重启后仍在）。
/// 离线写队列文件格式版本：写侧固定写当前版本，读侧遇到其他版本明确报错。
/// 旧队列文件没有这个字段，按 v1 宽松读取，避免一次升级就丢用户的离线写入。
pub const OUTBOX_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outbox {
    /// 队列文件格式版本（缺失 = 旧文件，按 v1 读）。
    #[serde(default = "default_outbox_schema_version")]
    pub schema_version: u32,
    /// 队列条目（严格 FIFO：按入队顺序推送）。
    pub entries: Vec<OutboxEntry>,
}

fn default_outbox_schema_version() -> u32 {
    OUTBOX_SCHEMA_VERSION
}

impl Default for Outbox {
    /// A fresh queue starts at the current format version (the derive would have produced 0).
    fn default() -> Self {
        Outbox { schema_version: OUTBOX_SCHEMA_VERSION, entries: Vec::new() }
    }
}

/// 队列文件路径：与缓存同目录（``~/.muse/cache``，MUSE_CACHE_DIR 可覆盖 ⇒ 测试隔离方便）。
pub fn outbox_path() -> PathBuf {
    crate::cache::cache_dir_for_outbox().join("outbox.json")
}

/// 生成稳定操作 id：时间戳（毫秒）+ 进程内计数器 + 随机后缀。
/// 目的不是密码学强度，而是**同一次业务操作内保持稳定**、跨操作不重复。
pub fn new_operation_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|value| value.as_millis() as u64).unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let entropy = (millis ^ (sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15))) as u32;
    format!("op-{millis:x}-{sequence:x}-{entropy:08x}")
}

impl Outbox {
    /// 从磁盘读取队列；文件不存在视为空队列（首次使用无异常）。
    /// 文件损坏时**显式失败**（不静默丢用户的离线写入）。
    pub fn load(path: &Path) -> Result<Outbox, String> {
        if !path.exists() {
            return Ok(Outbox::default());
        }
        let raw = std::fs::read_to_string(path).map_err(|error| format!("读取离线写队列失败：{error}"))?;
        if raw.trim().is_empty() {
            return Ok(Outbox::default());
        }
        let parsed: Outbox =
            serde_json::from_str(&raw).map_err(|error| format!("离线写队列文件损坏（不会静默丢弃你的离线写入）：{error}"))?;
        if parsed.schema_version != OUTBOX_SCHEMA_VERSION {
            return Err(format!(
                "离线写队列格式版本不匹配（文件 v{}，当前 CLI 支持 v{OUTBOX_SCHEMA_VERSION}）；请升级 CLI 或检查队列文件后重试",
                parsed.schema_version,
            ));
        }
        Ok(parsed)
    }

    /// 写回磁盘（原子替换，避免中途崩溃导致文件半写）。
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| format!("创建队列目录失败：{error}"))?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(|error| format!("序列化离线写队列失败：{error}"))?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, raw).map_err(|error| format!("写临时队列文件失败：{error}"))?;
        std::fs::rename(&temporary, path).map_err(|error| format!("替换队列文件失败：{error}"))?;
        Ok(())
    }

    /// 入队一条操作，返回其稳定 id。
    pub fn enqueue(&mut self, kind: &str, payload: serde_json::Value) -> String {
        let operation_id = new_operation_id();
        self.entries.push(OutboxEntry {
            operation_id: operation_id.clone(),
            kind: kind.to_string(),
            payload,
            state: EntryState::Pending,
            attempts: 0,
            last_error: None,
        });
        operation_id
    }

    /// 待推送条目数（pending 状态）。
    pub fn pending_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.state == EntryState::Pending).count()
    }

    /// 已隔离（永久失败）条目数。
    pub fn failed_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.state == EntryState::Failed).count()
    }
}
