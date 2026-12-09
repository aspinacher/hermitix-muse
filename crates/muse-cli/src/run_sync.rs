//! 离线写队列的同步命令（CLI：``musectl sync``）与离线入队（收藏切换 / 抽卡备注）。
//!
//! 语义（依据成熟实践）：
//!   * **严格 FIFO** 逐条推送（顺序敏感：create 与 update 同一行若顺序错则结果错）；
//!   * 成功 ⇒ **从队列移除**（服务端已确认）；
//!   * **永久错误**（业务拒绝 4xx）⇒ 标记为 failed 并**保留可见**，**不阻塞**后续条目（毒丸隔离）；
//!   * **瞬时错误**（网络/5xx）⇒ 保留 pending，退出码提示「可再次 sync 重试」；
//!   * ``--status`` 只报告不推送；``--discard-failed`` 显式丢弃已隔离条目（用户主动决定）。
//!   * 入队只收**设值型**操作（收藏目标状态、备注目标文本）⇒ 天然幂等，重放安全。

use muse_core::HistoryPatch;

use crate::cli::DrawNoteArgs;
use crate::commands::{api_error, build_client, resolve_human_json_format, resolved, CommandError, EXIT_OK};
use crate::config::MuseConfig;
use crate::outbox::{EntryState, Outbox, OutboxEntry};
use crate::output::render_envelope;

/// 同步结果摘要（JSON 输出用；结构化便于脚本判断是否还需重试）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    /// 本次成功推送的条目数。
    pub applied: usize,
    /// 因永久错误被隔离的条目数（保留可见，可 --discard-failed 丢弃）。
    pub failed: usize,
    /// 因瞬时错误仍待重试的条目数。
    pub pending: usize,
    /// 队列中仍保留的条目总数（成功移除后）。
    pub remaining: usize,
    /// 逐条结果（人类可读的失败原因）。
    pub details: Vec<String>,
}

/// 把一条队列条目推送到服务端。返回 Ok(()) 表示服务端已接受。
fn apply_entry(client: &muse_client::MuseClient, entry: &OutboxEntry) -> Result<(), muse_client::MuseClientError> {
    use muse_client::MuseClientError;
    match entry.kind.as_str() {
        "favorite-toggle" => {
            let id = entry.payload.get("id").and_then(|value| value.as_str()).ok_or_else(|| MuseClientError::Api {
                code: -1,
                message: "队列条目缺少收藏目标 id（队列文件损坏）".into(),
                trace_id: None,
            })?;
            let favorite = entry.payload.get("favorite").and_then(|value| value.as_bool()).ok_or_else(|| MuseClientError::Api {
                code: -1,
                message: "队列条目缺少 favorite 标志（队列文件损坏）".into(),
                trace_id: None,
            })?;
            // 设值语义 ⇒ 天然幂等：重放不会翻转。
            client.update_history_with_trace(id, &HistoryPatch { favorite: Some(favorite), note: None }).map(|_| ())
        }
        "history-note" => {
            let id = entry.payload.get("id").and_then(|value| value.as_str()).ok_or_else(|| MuseClientError::Api {
                code: -1,
                message: "队列条目缺少备注目标 id（队列文件损坏）".into(),
                trace_id: None,
            })?;
            let note = entry.payload.get("note").and_then(|value| value.as_str()).ok_or_else(|| MuseClientError::Api {
                code: -1,
                message: "队列条目缺少 note 内容（队列文件损坏）".into(),
                trace_id: None,
            })?;
            // 设值语义 ⇒ 天然幂等。
            client.update_history_with_trace(id, &HistoryPatch { favorite: None, note: Some(note.to_string()) }).map(|_| ())
        }
        other => Err(MuseClientError::Api {
            code: -1,
            message: format!("未知的队列操作类型：{other}（队列文件损坏或版本不兼容）"),
            trace_id: None,
        }),
    }
}

/// 判定错误是否为**永久错误**（业务拒绝，不应自动重试）。
fn is_permanent(error: &muse_client::MuseClientError) -> bool {
    matches!(error, muse_client::MuseClientError::Api { code, .. } if (400..500).contains(code))
}

/// 同步离线写队列。
pub(crate) fn run_sync(cli: &crate::cli::Cli, config: &MuseConfig, args: &crate::cli::SyncArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let format = resolve_human_json_format(args.format.as_ref(), cli.output.as_ref(), &resolved)?;
    let path = crate::outbox::outbox_path();
    let mut outbox = Outbox::load(&path).map_err(CommandError::usage)?;

    if args.discard_failed {
        let before = outbox.entries.len();
        outbox.entries.retain(|entry| entry.state != EntryState::Failed);
        let discarded = before - outbox.entries.len();
        outbox.save(&path).map_err(CommandError::usage)?;
        if discarded > 0 {
            println!("已丢弃 {discarded} 条被隔离的队列条目（它们此前因服务端拒绝而未同步）。");
        } else {
            println!("队列中没有需要丢弃的条目。");
        }
    }

    let mut applied = 0usize;
    let mut details: Vec<String> = Vec::new();
    let mut transient_error: Option<String> = None;

    if !args.status {
        let client = build_client(&resolved)?;
        // 严格 FIFO：逐条推送，成功即移除（服务端确认后）。
        let mut remaining: Vec<OutboxEntry> = Vec::new();
        for mut entry in outbox.entries.drain(..) {
            if entry.state == EntryState::Failed {
                // 已隔离的条目保留可见，不重试、不阻塞后续条目。
                remaining.push(entry);
                continue;
            }
            entry.attempts += 1;
            match apply_entry(&client, &entry) {
                Ok(()) => {
                    applied += 1;
                    details.push(format!("{} {} 已同步", entry.operation_id, entry.kind));
                }
                Err(error) if is_permanent(&error) => {
                    // 永久错误（业务拒绝）：隔离并保留，不自动重试（毒丸不丢，只是隔离）。
                    entry.state = EntryState::Failed;
                    entry.last_error = Some(error.to_string());
                    details.push(format!("{} {} 被服务端拒绝，已隔离：{}", entry.operation_id, entry.kind, error));
                    remaining.push(entry);
                }
                Err(error) => {
                    // 瞬时错误（网络/5xx）：保留 pending，下次 sync 再试。
                    entry.last_error = Some(error.to_string());
                    details.push(format!("{} {} 暂未同步（可再次 sync 重试）：{}", entry.operation_id, entry.kind, error));
                    remaining.push(entry);
                    transient_error = Some(error.to_string());
                }
            }
        }
        outbox.entries = remaining;
        outbox.save(&path).map_err(CommandError::usage)?;
    }

    let summary =
        SyncSummary { applied, failed: outbox.failed_count(), pending: outbox.pending_count(), remaining: outbox.entries.len(), details };
    let text = match format {
        crate::output::CliFormat::Human => render_sync_summary(&summary),
        _ => render_envelope(&summary, None),
    };
    print!("{text}");

    // 有瞬时错误 ⇒ 以「可重试」的非零退出码提示（与既有退出码契约一致：连接类 = 3）。
    if transient_error.is_some() {
        return Ok(crate::commands::EXIT_CONNECTION);
    }
    Ok(EXIT_OK)
}

/// 同步摘要的人读渲染。
fn render_sync_summary(summary: &SyncSummary) -> String {
    let mut out = format!(
        "离线写队列同步：成功 {} 条，隔离 {} 条，待重试 {} 条（队列剩余 {} 条）\n",
        summary.applied, summary.failed, summary.pending, summary.remaining
    );
    for detail in &summary.details {
        out.push_str(&format!("  {detail}\n"));
    }
    if summary.failed > 0 {
        out.push_str("  被隔离的条目不会自动重试；修正后可再次 sync，或用 --discard-failed 丢弃。\n");
    }
    if summary.pending > 0 {
        out.push_str("  待重试的条目会在下次 sync 时继续推送。\n");
    }
    out
}

/// 写入抽卡历史备注；离线时入队。
pub(crate) fn run_draw_note(cli: &crate::cli::Cli, config: &MuseConfig, args: &DrawNoteArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let format = resolve_human_json_format(args.format.as_ref(), cli.output.as_ref(), &resolved)?;
    let path = crate::outbox::outbox_path();

    if cli.offline {
        // 离线：入队（不触网）。payload 记录**目标状态**而非动作（设值语义 ⇒ 可安全重放）。
        let mut outbox = Outbox::load(&path).map_err(CommandError::usage)?;
        let operation_id = outbox.enqueue("history-note", serde_json::json!({ "id": args.id, "note": args.note }));
        outbox.save(&path).map_err(CommandError::usage)?;
        let pending = outbox.pending_count();
        println!(
            "已离线排队：备注写入（目标 {id}，操作 {operation_id}）。队列待同步 {pending} 条；联网后运行 `musectl sync` 推送。",
            id = args.id,
            operation_id = operation_id
        );
        return Ok(EXIT_OK);
    }

    let client = build_client(&resolved)?;
    let patch = HistoryPatch { favorite: None, note: Some(args.note.clone()) };
    let (updated, trace_id) = client.update_history_with_trace(&args.id, &patch).map_err(api_error)?;
    let text = match format {
        crate::output::CliFormat::Human => format!("备注已更新：{}\n", updated.note.unwrap_or_default()),
        _ => render_envelope(&updated, trace_id.as_deref()),
    };
    print!("{text}");
    Ok(EXIT_OK)
}

/// 收藏开关的离线入队（供 favorites toggle 复用）。
/// 返回 Some(操作 id) 表示已入队；None 表示不在离线模式。
pub(crate) fn enqueue_favorite_if_offline(cli: &crate::cli::Cli, id: &str, favorite: bool) -> Result<Option<String>, CommandError> {
    if !cli.offline {
        return Ok(None);
    }
    let path = crate::outbox::outbox_path();
    let mut outbox = Outbox::load(&path).map_err(CommandError::usage)?;
    // payload 记录**目标状态**（favorite: true/false）而非「翻转」动作——
    // 设值语义 ⇒ 重放不会把状态翻回去（若记「翻转」，重放会抵消自己）。
    let operation_id = outbox.enqueue("favorite-toggle", serde_json::json!({ "id": id, "favorite": favorite }));
    outbox.save(&path).map_err(CommandError::usage)?;
    Ok(Some(operation_id))
}
