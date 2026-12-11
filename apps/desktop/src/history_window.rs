use crate::run_bg;
use crate::ui::Ui;
use crate::ui_draw::{render_response, replay_from_history};
use crate::ui_shell::client;
use gtk::prelude::*;
use muse_core::{DrawResponse, HistoryPatch};

/// 抽卡历史：抽卡页内的视图（非弹窗）。由工具条「历史」按钮或过滤 chips 触发，
/// 数据渲染到 ui.history_list；支持查看原结果、按种子重抽、收藏切换、备注与删除（行内确认）。
pub(crate) fn show(ui: &Ui) {
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
    let favorite_only = ui.history_fav_only.get();
    ui.status.set_text(if favorite_only { "正在读取收藏历史…" } else { "正在读取全部历史…" });
    run_bg(move || client.history_filtered(100, favorite_only), {
        let ui = ui.clone();
        move |result: Result<Vec<DrawResponse>, _>| match result {
            Ok(items) => render(&ui, items),
            Err(error) => ui.status.set_text(&format!("读取历史失败：{error}")),
        }
    });
}

/// 把历史列表渲染进抽卡页历史视图，并切换到该视图。
fn render(ui: &Ui, items: Vec<DrawResponse>) {
    clear_list(&ui.history_list);
    if items.is_empty() {
        let empty = gtk::Label::new(Some(if ui.history_fav_only.get() {
            "暂无收藏的抽卡历史"
        } else {
            "暂无抽卡历史：完成一次抽卡后，这里会出现记录"
        }));
        empty.add_css_class("empty-state");
        empty.set_wrap(true);
        ui.history_list.append(&empty);
    }
    for item in items {
        add_history_row(ui, item);
    }
    ui.view_stack.set_visible_child_name("history");
}

fn add_history_row(ui: &Ui, item: DrawResponse) {
    let frame = gtk::Frame::new(None);
    let row = gtk::Box::new(gtk::Orientation::Vertical, 6);
    set_margins(&row, 8);
    let categories = item
        .groups
        .first()
        .map(|group| {
            group.items.iter().map(|material| crate::ui_shell::category_display(ui, &material.category)).collect::<Vec<_>>().join(" + ")
        })
        .unwrap_or_else(|| "无分类".into());
    let favorite = if item.favorite { "★" } else { "☆" };
    let fingerprint = if item.catalog_fingerprint.is_empty() {
        "旧版无指纹".into()
    } else {
        item.catalog_fingerprint.chars().take(12).collect::<String>()
    };
    let title = gtk::Label::new(Some(&format!(
        "{} 种子 {} · {} 轮 · {} · 指纹 {}",
        favorite,
        item.seed,
        item.groups.len(),
        categories,
        fingerprint
    )));
    title.set_halign(gtk::Align::Start);
    title.set_wrap(true);
    title.add_css_class("heading");
    row.append(&title);
    if let Some(note) = &item.note {
        let saved_note = gtk::Label::new(Some(&format!("已保存备注：{note}")));
        saved_note.set_halign(gtk::Align::Start);
        saved_note.set_wrap(true);
        row.append(&saved_note);
    }
    let note = gtk::Entry::new();
    // 备注上限来自服务端 bootstrap 下发的 history.note.max.length（反硬编码：改库即时生效）。
    let note_max = ui.limits.borrow().note_max_length;
    note.set_placeholder_text(Some(&format!("备注（最多 {note_max} 字）")));
    crate::ui_shortcuts::accessible_name(&note, "本次抽卡备注");
    note.set_max_length(note_max as i32);
    note.set_text(item.note.as_deref().unwrap_or(""));
    row.append(&note);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let view = gtk::Button::with_label("查看原结果");
    let replay = gtk::Button::with_label("按种子重抽");
    let favorite_button = gtk::Button::with_label(if item.favorite { "取消收藏" } else { "收藏" });
    let save_note = gtk::Button::with_label("保存备注");
    let delete = gtk::Button::with_label("删除");
    for button in [&view, &replay, &favorite_button, &save_note, &delete] {
        actions.append(button);
    }
    row.append(&actions);
    // 行内删除确认：不用弹窗；默认隐藏，点「删除」后就地展开。
    let confirm = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let confirm_text = gtk::Label::new(Some("确认删除？删除后无法恢复，可先收藏保留。"));
    confirm_text.set_halign(gtk::Align::Start);
    confirm_text.set_hexpand(true);
    let confirm_yes = gtk::Button::with_label("确认删除");
    let confirm_no = gtk::Button::with_label("取消");
    confirm.append(&confirm_text);
    confirm.append(&confirm_yes);
    confirm.append(&confirm_no);
    confirm.set_visible(false);
    row.append(&confirm);
    frame.set_child(Some(&row));
    ui.history_list.append(&frame);

    view.connect_clicked({
        let ui = ui.clone();
        let item = item.clone();
        move |_| {
            render_response(&ui, &item);
            ui.status.set_text("已载入历史原结果（未重新抽卡，不新增历史）。");
            ui.view_stack.set_visible_child_name("result");
        }
    });
    replay.connect_clicked({
        let ui = ui.clone();
        let item = item.clone();
        move |_| {
            ui.view_stack.set_visible_child_name("result");
            replay_from_history(&ui, item.clone());
        }
    });
    favorite_button.connect_clicked({
        let ui = ui.clone();
        let item = item.clone();
        move |_| {
            let client = match client(&ui) {
                Ok(value) => value,
                Err(error) => {
                    ui.status.set_text(&error);
                    return;
                }
            };
            let id = item.id.clone();
            let patch = HistoryPatch { favorite: Some(!item.favorite), note: None };
            run_bg(move || client.update_history(&id, &patch), {
                let ui = ui.clone();
                move |result: Result<DrawResponse, _>| match result {
                    Ok(updated) => {
                        // 若操作对象正是主窗口当前展示的结果，同步回写收藏态，
                        // 否则 ★ 按钮会用过期的 favorite 值再次 PATCH，造成误取消收藏。
                        let displayed_id = ui.last_draw.borrow().as_ref().map(|item| item.id.clone());
                        if displayed_id.as_deref() == Some(updated.id.as_str()) {
                            *ui.last_draw.borrow_mut() = Some(updated);
                            crate::ui_draw::refresh_favorite_button(&ui);
                        }
                        show(&ui);
                    }
                    Err(error) => ui.status.set_text(&format!("收藏更新失败：{error}")),
                }
            });
        }
    });
    save_note.connect_clicked({
        let ui = ui.clone();
        let item = item.clone();
        let note = note.clone();
        move |_| {
            let client = match client(&ui) {
                Ok(value) => value,
                Err(error) => {
                    ui.status.set_text(&error);
                    return;
                }
            };
            let id = item.id.clone();
            let patch = HistoryPatch { favorite: None, note: Some(note.text().to_string()) };
            run_bg(move || client.update_history(&id, &patch), {
                let ui = ui.clone();
                move |result: Result<DrawResponse, _>| match result {
                    Ok(_) => show(&ui),
                    Err(error) => ui.status.set_text(&format!("备注保存失败：{error}")),
                }
            });
        }
    });
    delete.connect_clicked({
        let confirm = confirm.clone();
        move |_| confirm.set_visible(true)
    });
    confirm_no.connect_clicked({
        let confirm = confirm.clone();
        move |_| confirm.set_visible(false)
    });
    confirm_yes.connect_clicked({
        let ui = ui.clone();
        let confirm = confirm.clone();
        move |_| {
            let client = match client(&ui) {
                Ok(value) => value,
                Err(error) => {
                    ui.status.set_text(&error);
                    return;
                }
            };
            let id = item.id.clone();
            run_bg(move || client.delete_history(&id), {
                let ui = ui.clone();
                let confirm = confirm.clone();
                move |result: Result<muse_core::DeleteResponse, _>| match result {
                    Ok(_) => {
                        confirm.set_visible(false);
                        show(&ui);
                    }
                    Err(error) => ui.status.set_text(&format!("历史删除失败：{error}")),
                }
            });
        }
    });
}

fn clear_list(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
fn set_margins<W: IsA<gtk::Widget>>(widget: &W, margin: i32) {
    widget.set_margin_top(margin);
    widget.set_margin_bottom(margin);
    widget.set_margin_start(margin);
    widget.set_margin_end(margin);
}
