//! 词条库导入/导出域（桌面端）：文件选择、parse_import_file（含单元测试）、
//! import_from / export_to 执行。2026-12-07 自 library_window.rs 拆出（规则 22：单文件 ≤800 行）。

use crate::run_bg;
use crate::ui::LogLevel;
use crate::ui_shell::{append_log, client, set_bar_status};
use gtk::prelude::*;
use muse_core::{MaterialExport, MaterialImportPayload, MaterialImportResult};

use crate::library_window::{load, selected_category_filter, LibraryUi};

/// 批量导入失败明细在界面日志里的展示条数上限：明细可很长，只展示前 N 条，
/// 其余引导用户看服务端响应。**引用它的文案必须插值本常量**——只改数字不改
/// 文案会让界面说谎（与 LOG_RING_MAX 同属「展示层容量用命名常量」，非业务配置）。
const IMPORT_ERROR_DISPLAY_LIMIT: usize = 10;

/// 导入文件选择：FileDialog 异步打开（GTK4 4.10 起 FileChooserNative 弃用，风险册 R3）；
/// 确认后读文件解析（兼容导出文件与导入请求体两种形态）再请求服务端。
/// 取消 = 回调收到 Err(Cancelled)：静默返回（反例：取消无副作用、不触发任何导入动作）。
pub(crate) fn choose_import_file(library: &LibraryUi) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title("导入自定义词条");
    dialog.set_accept_label(Some("导入"));
    let json_filter = gtk::FileFilter::new();
    json_filter.set_name(Some("词条 JSON 文件 (*.json)"));
    json_filter.add_pattern("*.json");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&json_filter);
    dialog.set_filters(Some(&filters));
    dialog.open(Some(&library.root.window), gtk::gio::Cancellable::NONE, {
        let library = library.clone();
        move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    import_from(&library, &path);
                }
            }
        }
    });
}
/// 导出文件选择：FileDialog 异步保存（弃用迁移同导入）；默认文件名 hermitix-muse-materials.json。
/// 取消 = 回调收到 Err(Cancelled)：静默返回（反例：取消无副作用、不触发任何导出动作）。
pub(crate) fn choose_export_file(library: &LibraryUi) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title("导出自定义词条");
    dialog.set_accept_label(Some("导出"));
    dialog.set_initial_name(Some("hermitix-muse-materials.json"));
    dialog.save(Some(&library.root.window), gtk::gio::Cancellable::NONE, {
        let library = library.clone();
        move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    export_to(&library, &path);
                }
            }
        }
    });
}
/// 解析导入文件：兼容 {items:[...]}（导入请求体）与 {kind,version,items:[...]}（本软件导出文件）
/// 两种形态——只提取 items 数组，条目内未知字段（如导出条目的 id）由 serde 默认忽略。
pub(crate) fn parse_import_file(text: &str) -> Result<MaterialImportPayload, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|error| format!("文件不是有效 JSON：{error}"))?;
    let items = value.get("items").ok_or_else(|| "文件缺少 items 字段：不是本软件导出的词条文件".to_string())?;
    serde_json::from_value(serde_json::json!({ "items": items })).map_err(|error| format!("词条数据无法解析：{error}"))
}

/// 导入执行：读文件与解析（数百 KB 级）在主线程完成，仅 HTTP 走后台；完成后刷新当前视图。
pub(crate) fn import_from(library: &LibraryUi, path: &std::path::Path) {
    let text = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) => {
            library.feedback.set_text(&format!("✘ 导入失败：无法读取文件：{error}"));
            append_log(&library.root, LogLevel::Error, &format!("词条导入读文件失败：{error}"));
            return;
        }
    };
    let payload = match parse_import_file(&text) {
        Ok(value) => value,
        Err(message) => {
            library.feedback.set_text(&format!("✘ 导入失败：{message}"));
            append_log(&library.root, LogLevel::Error, &format!("词条导入文件解析失败：{message}"));
            return;
        }
    };
    if payload.items.is_empty() {
        library.feedback.set_text("✘ 导入失败：文件不含任何词条。");
        return;
    }
    // The server rejects an import batch larger than material.import.batch.max allows (MuseMaterialAdmin.importMaterials),
    // so the client checks the same limit before sending the file and says how many entries the file holds.
    let batch_max = library.root.limits.borrow().material_import_batch_max;
    if payload.items.len() > batch_max as usize {
        library
            .feedback
            .set_text(&format!("✘ 导入失败：单次最多导入 {batch_max} 条（文件含 {} 条）：请拆成多个文件后再导入。", payload.items.len()));
        return;
    }
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => {
            library.feedback.set_text(&format!("✘ 导入失败：{error}"));
            return;
        }
    };
    let total = payload.items.len();
    library.status.set_text(&format!("正在导入 {total} 条词条…"));
    run_bg(move || client.import_materials(&payload), {
        let library = library.clone();
        move |result: Result<MaterialImportResult, _>| match result {
            Ok(data) => {
                library.feedback.set_text(&format!(
                    "✔ 导入完成：提交 {} 条，新增 {} 条，同名跳过 {} 条，失败 {} 条。",
                    data.total, data.imported, data.skipped, data.failed
                ));
                set_bar_status(&library.root, &format!("词条导入：新增 {} / 跳过 {} / 失败 {}", data.imported, data.skipped, data.failed));
                append_log(
                    &library.root,
                    LogLevel::Success,
                    &format!(
                        "词条批量导入完成：提交 {} 条，新增 {}，同名跳过 {}，失败 {}",
                        data.total, data.imported, data.skipped, data.failed
                    ),
                );
                for error in data.errors.iter().take(IMPORT_ERROR_DISPLAY_LIMIT) {
                    append_log(
                        &library.root,
                        LogLevel::Warn,
                        &format!("导入失败明细 #{}「{}」：{}", error.index, error.name, error.reason),
                    );
                }
                if data.errors.len() > IMPORT_ERROR_DISPLAY_LIMIT {
                    append_log(
                        &library.root,
                        LogLevel::Warn,
                        &format!(
                            "其余 {} 条失败明细见服务端响应（日志仅展示前 {} 条）",
                            data.errors.len() - IMPORT_ERROR_DISPLAY_LIMIT,
                            IMPORT_ERROR_DISPLAY_LIMIT
                        ),
                    );
                }
                load(&library);
            }
            Err(error) => {
                library.feedback.set_text(&format!("✘ 导入失败：{error}"));
                library.status.set_text(&format!("导入失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条批量导入失败：{error}"));
            }
        }
    });
}

/// 导出执行：服务端只导出当前用户自定义词条（含停用，不含内置与联网缓存）；
/// 拉取在后台完成，序列化与落盘（数百 KB 级）在主线程回调完成。
pub(crate) fn export_to(library: &LibraryUi, path: &std::path::Path) {
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => {
            library.feedback.set_text(&format!("✘ 导出失败：{error}"));
            return;
        }
    };
    let category = selected_category_filter(library);
    library.status.set_text("正在导出自定义词条…");
    run_bg(move || client.export_materials(category.as_deref()), {
        let library = library.clone();
        let path = path.to_path_buf();
        move |result: Result<MaterialExport, _>| match result {
            Ok(data) => {
                let count = data.items.len();
                let outcome = serde_json::to_string_pretty(&data)
                    .map_err(|error| format!("序列化失败：{error}"))
                    .and_then(|body| std::fs::write(&path, body).map_err(|error| format!("写入失败：{error}")));
                match outcome {
                    Ok(_) => {
                        library.feedback.set_text(&format!("✔ 导出完成：{count} 条自定义词条已写入 {}。", path.display()));
                        set_bar_status(&library.root, &format!("词条导出：{count} 条"));
                        append_log(&library.root, LogLevel::Success, &format!("词条批量导出：{count} 条 → {}", path.display()));
                    }
                    Err(message) => {
                        library.feedback.set_text(&format!("✘ 导出失败：{message}"));
                        append_log(&library.root, LogLevel::Error, &format!("词条导出落盘失败：{message}"));
                    }
                }
            }
            Err(error) => {
                library.feedback.set_text(&format!("✘ 导出失败：{error}"));
                library.status.set_text(&format!("导出失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条批量导出失败：{error}"));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小合法词条（六必填 + tags；档案字段可选）。
    fn item(name: &str) -> String {
        format!(
            "{{\"category\":\"character\",\"name\":\"{name}\",\"summary\":\"一段不少于二十字的摘要文本，用于导入校验。\",\"tags\":[\"原型\"]}}"
        )
    }

    #[test]
    fn parses_import_request_shape() {
        // 导入请求体形态 {items:[...]}：直接解析出条目。
        let text = format!("{{\"items\":[{}]}}", item("甲"));
        let payload = parse_import_file(&text).expect("请求体形态应可解析");
        assert_eq!(payload.items.len(), 1);
        assert_eq!(payload.items[0].name, "甲");
        assert_eq!(payload.items[0].category, "character");
    }

    #[test]
    fn parses_export_file_shape_ignoring_unknown_fields() {
        // 本软件导出文件形态 {kind,version,items:[...]}：kind/version 与条目内的 id 均被忽略。
        let mut entry: serde_json::Value = serde_json::from_str(&item("乙")).expect("测试词条应为合法 JSON");
        entry.as_object_mut().unwrap().insert("id".to_string(), serde_json::json!("ignored"));
        let text = serde_json::json!({ "kind": "muse-materials", "version": "1", "items": [entry] }).to_string();
        let payload = parse_import_file(&text).expect("导出文件形态应可解析");
        assert_eq!(payload.items.len(), 1);
        assert_eq!(payload.items[0].name, "乙");
    }

    #[test]
    fn rejects_invalid_json() {
        let error = parse_import_file("{ not json").expect_err("坏 JSON 必须报错");
        assert!(error.contains("文件不是有效 JSON"), "错误文案应指明 JSON 无效：{error}");
    }

    #[test]
    fn rejects_missing_items() {
        let error = parse_import_file("{\"kind\":\"x\"}").expect_err("缺 items 必须报错");
        assert!(error.contains("缺少 items"), "错误文案应指明缺 items：{error}");
    }

    #[test]
    fn rejects_items_with_wrong_field_types() {
        // items 内字段类型错误（summary 是数字）→ serde 解析失败。
        let text = "{\"items\":[{\"category\":\"character\",\"name\":\"丙\",\"summary\":123,\"tags\":[]}]}";
        let error = parse_import_file(text).expect_err("字段类型错误必须报错");
        assert!(error.contains("词条数据无法解析"), "错误文案应指明数据不可解析：{error}");
    }

    #[test]
    fn archive_fields_are_optional() {
        // 档案六字段缺省合法（serde default）——预埋/历史文件不因缺档案被拒。
        let payload = parse_import_file(&format!("{{\"items\":[{}]}}", item("丁"))).expect("缺档案字段应可解析");
        assert!(payload.items[0].appearance.is_none());
        assert!(payload.items[0].current_status.is_none());
    }
}
