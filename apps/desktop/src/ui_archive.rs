//! 档案展示与离屏截图域：词条档案字段解析（服务端 category_fields 驱动）、档案分层渲染、
//! Popover 离屏快照。2026-12-07 自 ui.rs 拆出（规则 22）。ui.rs 经 use 引用；原位置留指针。

use crate::ui::{Ui, UNPROVIDED_NOTE};
use crate::ui_shell::category_kind;
use gtk::prelude::*;

pub(crate) fn archive_fields(ui: &Ui, category_id: &str) -> Vec<(String, String)> {
    let pick = |rows: &[muse_core::CategoryField], cid: &str| -> Vec<(String, String)> {
        let mut matched: Vec<&muse_core::CategoryField> = rows.iter().filter(|field| field.category_id == cid).collect();
        matched.sort_by_key(|field| field.sort_order);
        matched.into_iter().map(|field| (field.field_key.clone(), field.label.clone())).collect()
    };
    let rows = ui.category_fields.borrow();
    let direct = pick(&rows, category_id);
    if !direct.is_empty() {
        return direct;
    }
    let sentinel = if category_kind(ui, category_id) == "fiction" { "fiction-default" } else { "real-default" };
    pick(&rows, sentinel)
}

/// field_key → 素材档案列取值：与 muse_material 物理列一一对应（schema 映射，非业务字典）。
pub(crate) fn archive_value<'a>(item: &'a muse_core::Material, key: &str) -> Option<&'a str> {
    let value = match key {
        "appearance" => item.appearance.as_ref(),
        "personality" => item.personality.as_ref(),
        "background" => item.background.as_ref(),
        "abilities" => item.abilities.as_ref(),
        "habits" => item.habits.as_ref(),
        "relations" => item.relations.as_ref(),
        "current_status" => item.current_status.as_ref(),
        _ => None,
    };
    value.map(String::as_str)
}

/// UI 基础设施（labeled/scrolled/页签/日志/状态栏）已拆至 ui_shell.rs（规则 22）。
/// 档案分层展示：左边框轻量分组，逐行「标题 + 内容」；标题与顺序由服务端 category_fields 下发，
/// 「当前状态」未提供时显式标记（不与漏渲染混淆），无任何档案内容时不渲染整块。
pub(crate) fn append_archives(ui: &Ui, container: &gtk::Box, item: &muse_core::Material) {
    let fields = archive_fields(ui, &item.category);
    let pairs: Vec<(String, String, bool)> = fields
        .iter()
        .filter(|(key, _)| key.as_str() != "current_status")
        .filter_map(|(key, label)| {
            archive_value(item, key).map(str::trim).filter(|text| !text.is_empty()).map(|text| (label.clone(), text.to_string(), false))
        })
        .collect();
    let status_row: Option<(String, String, bool)> = fields.iter().find(|(key, _)| key.as_str() == "current_status").map(|(_, label)| {
        let provided = archive_value(item, "current_status").map(str::trim).filter(|text| !text.is_empty());
        (label.clone(), provided.unwrap_or(UNPROVIDED_NOTE).to_string(), provided.is_none())
    });
    if pairs.is_empty() && status_row.is_none() {
        return;
    }
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    archive_box.add_css_class("archive-block");
    for (title, text, unprovided) in pairs.into_iter().chain(status_row) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let key = gtk::Label::new(Some(title.as_str()));
        key.add_css_class("archive-key");
        key.set_width_chars(6);
        key.set_halign(gtk::Align::Start);
        key.set_valign(gtk::Align::Start);
        let value = gtk::Label::new(Some(text.as_str()));
        if unprovided {
            value.add_css_class("dim-label");
        }
        value.add_css_class("archive-value");
        value.set_wrap(true);
        value.set_xalign(0.0);
        value.set_hexpand(true);
        value.set_halign(gtk::Align::Start);
        row.append(&key);
        row.append(&value);
        archive_box.append(&row);
    }
    container.append(&archive_box);
}
