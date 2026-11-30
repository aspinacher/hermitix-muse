use crate::run_bg;
use crate::ui::{client, render_response, replay_from_history, Ui};
use gtk::prelude::*;
use muse_core::{DrawResponse, HistoryPatch};
use std::cell::Cell;
use std::rc::Rc;

pub(crate) fn show(ui: &Ui) { show_filtered(ui, false); }

fn show_filtered(ui: &Ui, favorite_only: bool) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    ui.status.set_text(if favorite_only { "正在读取收藏历史…" } else { "正在读取全部历史…" });
    run_bg(move || client.history_filtered(100, favorite_only), {
        let ui = ui.clone();
        move |result: Result<Vec<DrawResponse>, _>| match result {
            Ok(items) => open_window(&ui, items, favorite_only),
            Err(error) => ui.status.set_text(&format!("读取历史失败：{error}")),
        }
    });
}

fn open_window(ui: &Ui, items: Vec<DrawResponse>, favorite_only: bool) {
    let window = gtk::Window::builder().title("抽卡历史 · 原结果 / 重抽 / 收藏")
        .transient_for(&ui.window).modal(true).default_width(980).default_height(700).build();
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    set_margins(&container, 12);
    let current = Rc::new(Cell::new(favorite_only));
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let all = gtk::Button::with_label("全部历史");
    let favorites = gtk::Button::with_label("仅收藏");
    filters.append(&all); filters.append(&favorites);
    container.append(&filters);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    if items.is_empty() { list.append(&gtk::Label::new(Some("暂无匹配的抽卡历史"))); }
    for item in items { add_history_row(ui, &window, &list, item, &current); }
    container.append(&scrolled(&list));
    window.set_child(Some(&container));
    all.connect_clicked({ let ui = ui.clone(); let window = window.clone(); move |_| { window.close(); show_filtered(&ui, false); } });
    favorites.connect_clicked({ let ui = ui.clone(); let window = window.clone(); move |_| { window.close(); show_filtered(&ui, true); } });
    window.present();
}

fn add_history_row(ui: &Ui, history_window: &gtk::Window, list: &gtk::Box, item: DrawResponse, current: &Rc<Cell<bool>>) {
    let frame = gtk::Frame::new(None);
    let row = gtk::Box::new(gtk::Orientation::Vertical, 6);
    set_margins(&row, 8);
    let categories = item.groups.first().map(|group| group.items.iter()
        .map(|material| crate::ui::category_display(ui, &material.category)).collect::<Vec<_>>().join(" + "))
        .unwrap_or_else(|| "无分类".into());
    let favorite = if item.favorite { "★" } else { "☆" };
    let fingerprint = if item.catalog_fingerprint.is_empty() { "旧版无指纹".into() }
        else { item.catalog_fingerprint.chars().take(12).collect::<String>() };
    let title = gtk::Label::new(Some(&format!("{} 种子 {} · {} 轮 · {} · 指纹 {}",
        favorite, item.seed, item.groups.len(), categories, fingerprint)));
    title.set_halign(gtk::Align::Start); title.set_wrap(true); title.add_css_class("heading");
    row.append(&title);
    if let Some(note) = &item.note {
        let saved_note = gtk::Label::new(Some(&format!("已保存备注：{note}")));
        saved_note.set_halign(gtk::Align::Start); saved_note.set_wrap(true);
        row.append(&saved_note);
    }
    let note = gtk::Entry::new();
    note.set_placeholder_text(Some("备注（最多 500 字）")); note.set_max_length(500);
    note.set_text(item.note.as_deref().unwrap_or(""));
    row.append(&note);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let view = gtk::Button::with_label("查看原结果");
    let replay = gtk::Button::with_label("按种子重抽");
    let favorite_button = gtk::Button::with_label(if item.favorite { "取消收藏" } else { "收藏" });
    let save_note = gtk::Button::with_label("保存备注");
    let delete = gtk::Button::with_label("删除");
    for button in [&view, &replay, &favorite_button, &save_note, &delete] { actions.append(button); }
    row.append(&actions);
    frame.set_child(Some(&row)); list.append(&frame);

    view.connect_clicked({
        let ui = ui.clone(); let window = history_window.clone(); let item = item.clone();
        move |_| {
            render_response(&ui, &item);
            ui.status.set_text("已载入历史原结果；未重新抽卡，也未新增历史记录。");
            window.close();
        }
    });
    replay.connect_clicked({
        let ui = ui.clone(); let window = history_window.clone(); let item = item.clone();
        move |_| { window.close(); replay_from_history(&ui, item.clone()); }
    });
    favorite_button.connect_clicked({
        let ui = ui.clone(); let window = history_window.clone(); let item = item.clone(); let current = current.clone();
        move |_| {
            let client = match client(&ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
            let id = item.id.clone();
            let patch = HistoryPatch { favorite: Some(!item.favorite), note: None };
            run_bg(move || client.update_history(&id, &patch), {
                let ui = ui.clone(); let window = window.clone(); let current = current.clone();
                move |result: Result<DrawResponse, _>| match result {
                    Ok(updated) => {
                        // 若操作对象正是主窗口当前展示的结果，同步回写收藏态，
                        // 否则 ★ 按钮会用过期的 favorite 值再次 PATCH，造成误取消收藏。
                        let displayed_id = ui.last_draw.borrow().as_ref().map(|item| item.id.clone());
                        if displayed_id.as_deref() == Some(updated.id.as_str()) {
                            *ui.last_draw.borrow_mut() = Some(updated);
                            crate::ui::refresh_favorite_button(&ui);
                        }
                        window.close(); show_filtered(&ui, current.get());
                    }
                    Err(error) => ui.status.set_text(&format!("收藏更新失败：{error}")),
                }
            });
        }
    });
    save_note.connect_clicked({
        let ui = ui.clone(); let window = history_window.clone(); let item = item.clone(); let note = note.clone(); let current = current.clone();
        move |_| {
            let client = match client(&ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
            let id = item.id.clone();
            let patch = HistoryPatch { favorite: None, note: Some(note.text().to_string()) };
            run_bg(move || client.update_history(&id, &patch), {
                let ui = ui.clone(); let window = window.clone(); let current = current.clone();
                move |result: Result<DrawResponse, _>| match result {
                    Ok(_) => { window.close(); show_filtered(&ui, current.get()); }
                    Err(error) => ui.status.set_text(&format!("备注保存失败：{error}")),
                }
            });
        }
    });
    delete.connect_clicked({
        let ui = ui.clone(); let window = history_window.clone(); let item = item.clone(); let current = current.clone();
        move |_| { confirm_delete(&ui, &window, item.id.clone(), current.clone()); }
    });
}

fn confirm_delete(ui: &Ui, history_window: &gtk::Window, id: String, current: Rc<Cell<bool>>) {
    let dialog = gtk::MessageDialog::new(Some(history_window), gtk::DialogFlags::MODAL,
        gtk::MessageType::Warning, gtk::ButtonsType::YesNo, "确定删除这条抽卡历史？");
    dialog.set_secondary_text(Some("删除后无法恢复；如果只想保留结果，可先收藏或导出。"));
    dialog.connect_response({
        let ui = ui.clone(); let history_window = history_window.clone(); let current = current.clone();
        move |dialog, response| {
            dialog.close();
            if response != gtk::ResponseType::Yes { return; }
            let client = match client(&ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
            let id = id.clone();
            run_bg(move || client.delete_history(&id), {
                let ui = ui.clone(); let history_window = history_window.clone(); let current = current.clone();
                move |result: Result<muse_core::DeleteResponse, _>| match result {
                    Ok(_) => { history_window.close(); show_filtered(&ui, current.get()); }
                    Err(error) => ui.status.set_text(&format!("历史删除失败：{error}")),
                }
            });
        }
    });
    dialog.present();
}

fn scrolled<W: IsA<gtk::Widget>>(widget: &W) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).child(widget).build()
}
fn set_margins<W: IsA<gtk::Widget>>(widget: &W, margin: i32) {
    widget.set_margin_top(margin); widget.set_margin_bottom(margin);
    widget.set_margin_start(margin); widget.set_margin_end(margin);
}
