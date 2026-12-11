//! CLI 离线写队列与同步的专项测试（2026-12-09 第十二批）。
//!
//! 独立成文件的原因：``tests.rs`` 已接近规则22 的 800 行上限，本组测试单独成文件，
//! 避免把主测试文件推过线（行数机检 check-code-lines.ps1 会当场拦下）。

use crate::cli::Cli;
use crate::commands;
use crate::config::MuseConfig;
use clap::Parser;
use std::fs;

/// 复用主测试文件里的 mock server（只接受一个连接 ⇒ 多发请求必连接失败）。
use crate::tests::one_shot_server;
/// 复用主测试文件里的临时目录与环境锁助手。
use crate::tests::{env_guard, temp_dir};
// ---- 离线写队列（outbox）与 sync ----

/// 正例：旧队列文件（没有格式版本字段）仍可读——升级不能丢用户待推送的离线写入。
#[test]
fn outbox_without_version_field_is_read_as_current_version() {
    let dir = temp_dir("outbox-legacy");
    let path = dir.join("outbox.json");
    std::fs::write(
        &path,
        r#"{"entries":[{"operationId":"op-1","kind":"history-note","payload":{"id":"d1","note":"旧队列"},"state":"pending","attempts":0,"lastError":null}]}"#,
    )
    .expect("写旧队列文件");
    let loaded = crate::outbox::Outbox::load(&path).expect("旧队列应可读");
    assert_eq!(loaded.entries.len(), 1, "旧队列的条目不应丢失");
    assert_eq!(loaded.schema_version, crate::outbox::OUTBOX_SCHEMA_VERSION);
}

/// 反例：队列文件版本高于当前 CLI 时明确报错，不静默当作空队列。
#[test]
fn outbox_with_unknown_version_is_rejected_with_a_clear_message() {
    let dir = temp_dir("outbox-future");
    let path = dir.join("outbox.json");
    std::fs::write(&path, r#"{"schemaVersion":99,"entries":[]}"#).expect("写未来版本队列");
    let error = crate::outbox::Outbox::load(&path).expect_err("版本不符应报错");
    assert!(error.contains("版本不匹配"), "错误应说明版本不匹配：{error}");
    assert!(error.contains("99"), "错误应给出文件里的版本号：{error}");
}
/// 正例：入队后条目持久化、顺序保持、状态为 pending。
#[test]
fn outbox_enqueue_persists_fifo_pending_entries() {
    let dir = temp_dir("outbox");
    let path = dir.join("outbox.json");
    let mut outbox = crate::outbox::Outbox::default();
    let first = outbox.enqueue("favorite-toggle", serde_json::json!({ "id": "d1", "favorite": true }));
    let second = outbox.enqueue("history-note", serde_json::json!({ "id": "d2", "note": "备注" }));
    outbox.save(&path).expect("保存队列");

    let loaded = crate::outbox::Outbox::load(&path).expect("读取队列");
    assert_eq!(loaded.entries.len(), 2, "两条都应持久化");
    assert_eq!(loaded.entries[0].operation_id, first, "FIFO：先入队的在前");
    assert_eq!(loaded.entries[1].operation_id, second);
    assert_eq!(loaded.pending_count(), 2);
    assert_eq!(loaded.failed_count(), 0);
    assert_ne!(first, second, "不同操作必须有不同 id（幂等键唯一）");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：队列文件不存在时视为空队列（首次使用无异常）。
#[test]
fn outbox_load_missing_file_is_empty() {
    let dir = temp_dir("outbox-missing");
    let loaded = crate::outbox::Outbox::load(&dir.join("none.json")).expect("缺文件应为空队列");
    assert!(loaded.entries.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

/// 反例：队列文件损坏时**显式失败**——绝不静默丢弃用户的离线写入。
#[test]
fn outbox_load_corrupt_file_fails_explicitly() {
    let dir = temp_dir("outbox-corrupt");
    let path = dir.join("outbox.json");
    fs::write(&path, "{不是合法 JSON").expect("写损坏文件");
    let error = crate::outbox::Outbox::load(&path).expect_err("损坏文件必须报错");
    assert!(error.contains("损坏"), "错误信息应说明文件损坏：{error}");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：离线模式下收藏切换入队（不触网），且 payload 记录**目标状态**而非「翻转」——
/// 设值语义才能安全重放（若记翻转，重放会抵消自己）。
#[test]
fn offline_favorite_toggle_is_queued_with_target_state() {
    let _guard = env_guard();
    let dir = temp_dir("outbox-fav");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    let cli = Cli::parse_from(["musectl", "--offline", "favorites", "toggle", "d1"]);
    let code = commands::run(cli, MuseConfig::default()).expect("离线收藏切换应入队成功");
    assert_eq!(code, commands::EXIT_OK);
    let loaded = crate::outbox::Outbox::load(&crate::outbox::outbox_path()).expect("读队列");
    assert_eq!(loaded.entries.len(), 1, "应入队一条");
    assert_eq!(loaded.entries[0].kind, "favorite-toggle");
    assert_eq!(loaded.entries[0].payload["favorite"], serde_json::json!(true), "payload 应是目标状态");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：离线模式下备注写入入队。
#[test]
fn offline_draw_note_is_queued() {
    let _guard = env_guard();
    let dir = temp_dir("outbox-note");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    let cli = Cli::parse_from(["musectl", "--offline", "draw-note", "d1", "--note", "我的备注"]);
    let code = commands::run(cli, MuseConfig::default()).expect("离线备注写入应入队成功");
    assert_eq!(code, commands::EXIT_OK);
    let loaded = crate::outbox::Outbox::load(&crate::outbox::outbox_path()).expect("读队列");
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].kind, "history-note");
    assert_eq!(loaded.entries[0].payload["note"], serde_json::json!("我的备注"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：sync 推送成功后队列清空（服务端确认即移除）。
#[test]
fn sync_applies_queued_entry_and_clears_queue() {
    let _guard = env_guard();
    let dir = temp_dir("outbox-sync");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    let mut outbox = crate::outbox::Outbox::default();
    outbox.enqueue("favorite-toggle", serde_json::json!({ "id": "d1", "favorite": true }));
    outbox.save(&crate::outbox::outbox_path()).expect("写队列");

    let body = r#"{"code":0,"message":"ok","data":{"id":"d1","groups":[],"format":"json","content":"{}","warnings":[],"createdAt":null,"seed":42,"favorite":true,"note":null},"traceId":"t1"}"#;
    let (port, handle) = one_shot_server(body);
    let cli = Cli::parse_from(["musectl", "--server", &format!("http://127.0.0.1:{port}"), "--token", "smoke-token", "sync"]);
    let code = commands::run(cli, MuseConfig::default()).expect("sync 应成功");
    assert_eq!(code, commands::EXIT_OK);
    let request = handle.join().expect("mock 线程结束");
    assert!(request.contains("PATCH /api/muse/draws/d1"), "sync 应推送队列条目：{request}");
    assert!(request.contains("\"favorite\":true"), "应发送目标状态：{request}");
    let loaded = crate::outbox::Outbox::load(&crate::outbox::outbox_path()).expect("读队列");
    assert!(loaded.entries.is_empty(), "服务端确认后应从队列移除");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：sync --status 只报告队列状态，不发任何请求（离线也可用）。
#[test]
fn sync_status_reports_without_requesting_server() {
    let _guard = env_guard();
    let dir = temp_dir("outbox-status");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    let mut outbox = crate::outbox::Outbox::default();
    outbox.enqueue("history-note", serde_json::json!({ "id": "d1", "note": "x" }));
    outbox.save(&crate::outbox::outbox_path()).expect("写队列");

    // 指向不可用端口：--status 不得发请求，故不应报连接错误。
    let cli = Cli::parse_from(["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "--offline", "sync", "--status"]);
    let code = commands::run(cli, MuseConfig::default()).expect("--status 不应触网");
    assert_eq!(code, commands::EXIT_OK);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}
