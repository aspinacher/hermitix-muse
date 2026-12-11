//! 抽卡目的域：侧栏/管理面板渲染（chips·列表·表单）、新建/编辑/停用/删除（两步确认）、
//! 目的词条勾选装载与保存。2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）。
//! ui.rs 经 `use crate::ui_purpose::*;`（或按函数）引用；原位置留指针。

use std::rc::Rc;

use crate::ui::LogLevel;
use gtk::prelude::*;

use crate::run_bg;
use crate::ui::Ui;
use crate::ui_shell::{append_log, client, load_purposes};
/// 从目的缓存按当前工程重渲染侧栏目的列表（切换项目/装载后即时联动，不重复请求）。
pub(crate) fn refresh_purpose_chips(ui: &Rc<Ui>) {
    render_draw_purposes(ui);
}

/// 当前工程语境下选中目的的一致性（P1 验收④）：active_purpose_id 不属于当前工程、
/// 已停用或语境为空时清空——切换/退出语境后不得携带他项目或停用目的发起抽卡。
pub(crate) fn sync_active_purpose_to_project(ui: &Rc<Ui>) {
    let active = ui.active_purpose_id.borrow().clone();
    let Some(active_id) = active else { return };
    let project_id = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    let valid = match project_id.as_deref() {
        Some(project) => ui
            .purposes_cache
            .borrow()
            .iter()
            .any(|purpose| purpose.id == active_id && purpose.enabled && purpose.project_id.as_deref() == Some(project)),
        None => false,
    };
    if !valid {
        *ui.active_purpose_id.borrow_mut() = None;
    }
}

// ===== 项目一级页：项目是抽卡目的的唯一归属（Project 1..* Purpose），有独立管理入口，不藏在目的表单里 =====

/// 清除当前分类勾选（互斥用）：目的与分类二选一（原型 W-04 / H4）。
/// 返回是否真的清掉了勾选（用于反馈文案区分「已取消分类选择」与原本就未勾选）。
/// 注：取消 ToggleButton 会触发它自己的 toggled 处理器，而分类处理器只在 `is_active()` 为真时动作，
/// 故此处不会递归触发「清目的」的分支。
fn clear_category_selection(ui: &Rc<Ui>) -> bool {
    let mut cleared = false;
    for (_, button) in ui.categories.borrow().iter() {
        if button.is_active() {
            button.set_active(false);
            cleared = true;
        }
    }
    cleared
}
/// 抽卡页「管理目的」面板（项目工作台移除后迁入，2026-12-06）：
/// 每行 = 目的名 + 编辑 / 停用启用 / 删除（两步确认）；点击名选用并留在抽卡页；
/// 归档工程冻结管理操作；列表重建即解除删除确认态。
pub(crate) fn render_purpose_manage_list(ui: &Rc<Ui>) {
    while let Some(child) = ui.purpose_manage_list.first_child() {
        ui.purpose_manage_list.remove(&child);
    }
    disarm_purpose_delete(ui);
    let purposes = ui.purposes_cache.borrow().clone();
    let project_archived = ui
        .active_project
        .borrow()
        .as_ref()
        .and_then(|(id, _)| ui.projects_cache.borrow().iter().find(|project| &project.id == id).map(|project| project.status.clone()))
        .map(|status| status == "ARCHIVED")
        .unwrap_or(false);
    let active_id = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    let mut owned: Vec<muse_core::Purpose> =
        purposes.iter().filter(|purpose| purpose.project_id.as_deref() == active_id.as_deref()).cloned().collect();
    owned.sort_by(|a, b| a.name.cmp(&b.name));
    if owned.is_empty() {
        let hint = gtk::Label::new(Some("当前工程下暂无抽卡目的：点「＋ 新建目的」为它勾选词条集合。"));
        hint.add_css_class("dim-label");
        hint.set_wrap(true);
        hint.set_max_width_chars(24);
        ui.purpose_manage_list.append(&hint);
        return;
    }
    for purpose in owned {
        let disabled = !purpose.enabled;
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let chip_label = if disabled { format!("{}（已停用）", purpose.name) } else { purpose.name.clone() };
        let button = gtk::ToggleButton::with_label(&chip_label);
        button.add_css_class("chip");
        button.set_hexpand(true);
        button.set_tooltip_text(Some(if disabled {
            "停用目的不参与抽卡：点「启用」恢复后可选用"
        } else {
            "点击选用该目的（与分类勾选互斥）"
        }));
        if disabled {
            button.set_sensitive(false);
        }
        if !disabled && ui.active_purpose_id.borrow().as_deref() == Some(purpose.id.as_str()) {
            button.set_active(true);
        }
        let pid = purpose.id.clone();
        let name = purpose.name.clone();
        button.connect_toggled({
            let ui = ui.clone();
            move |toggled| {
                if toggled.is_active() {
                    *ui.active_purpose_id.borrow_mut() = Some(pid.clone());
                    // 互斥即时清除（原型 W-04「互斥选择即时清除并反馈」+ H4「冲突即时清除并告知」）：
                    // 选中目的即取消**全部分类勾选**——与分类侧对称（分类侧勾选时清目的选择）。
                    // 此前只有分类侧有清除、目标侧缺，用户会看到「目的已选 + 分类也勾着」直到抽卡才被拦。
                    let cleared = clear_category_selection(&ui);
                    refresh_purpose_chips(&ui);
                    ui.status.set_text(&format!(
                        "已选用目的「{}」{}：点「随机抽卡」开始。",
                        name,
                        if cleared { "；已取消分类选择" } else { "" }
                    ));
                }
            }
        });
        row.append(&button);
        let edit_btn = gtk::Button::with_label("编辑");
        edit_btn.add_css_class("tool-btn");
        let status_btn = gtk::Button::with_label(if disabled { "启用" } else { "停用" });
        status_btn.add_css_class("tool-btn");
        let delete_btn = gtk::Button::with_label("删除");
        delete_btn.add_css_class("tool-btn");
        if project_archived {
            for (widget, tip) in [
                (&edit_btn, "已归档工程冻结名下目的：请先恢复工程"),
                (&status_btn, "已归档工程冻结名下目的：请先恢复工程"),
                (&delete_btn, "已归档工程冻结名下目的：请先恢复工程"),
            ] {
                widget.set_sensitive(false);
                widget.set_tooltip_text(Some(tip));
            }
        } else {
            edit_btn.set_tooltip_text(Some("回填该目的的名称与词条勾选态，全量修改（保存后整体替换）"));
            status_btn.set_tooltip_text(Some(if disabled {
                "启用后恢复参与抽卡"
            } else {
                "停用后退出抽卡选择与偏好挂靠"
            }));
            delete_btn.set_tooltip_text(Some("删除该目的及其词条集合配置：首次点击进入确认态，再次点击执行"));
            let _purpose_id = purpose.id.clone();
            edit_btn.connect_clicked({
                let ui = ui.clone();
                let pid = purpose.id.clone();
                move |_| {
                    if let Some(target) = ui.purposes_cache.borrow().iter().find(|p| p.id == pid).cloned() {
                        open_purpose_form_edit(&ui, &target);
                    }
                }
            });
            let enable = !disabled;
            status_btn.connect_clicked({
                let ui = ui.clone();
                let sid = purpose.id.clone();
                move |_| toggle_purpose_enabled(&ui, sid.clone(), enable)
            });
            let del_name = purpose.name.clone();
            delete_btn.connect_clicked({
                let ui = ui.clone();
                let button = delete_btn.clone();
                let did = purpose.id.clone();
                move |_| delete_purpose(&ui, did.clone(), del_name.clone(), &button)
            });
        }
        row.append(&edit_btn);
        row.append(&status_btn);
        row.append(&delete_btn);
        ui.purpose_manage_list.append(&row);
    }
}

/// 抽卡目的删除（两步确认，2026-12-06 迁入抽卡页管理面板）：首次点击进入确认态并警示，
/// 再次点击执行；切换编辑/停用操作或列表重建自动解除确认态。删除选中目的时同步清空选中态与编辑态。
pub(crate) fn delete_purpose(ui: &Rc<Ui>, id: String, name: String, button: &gtk::Button) {
    let mut armed = ui.purpose_delete_armed.borrow_mut();
    if let Some((_, previous)) = armed.as_ref() {
        previous.set_label("删除");
    }
    if armed.as_ref().map(|(armed_id, _)| armed_id == &id).unwrap_or(false) {
        *armed = None;
        drop(armed);
        let client = match client(ui) {
            Ok(value) => value,
            Err(error) => {
                ui.purpose_status.set_text(&error);
                return;
            }
        };
        let deleted_id = id.clone();
        let armed_button = button.clone();
        ui.purpose_status.set_text(&format!("正在删除目的「{name}」…"));
        run_bg(move || client.delete_purpose(&id), {
            let ui = ui.clone();
            move |result: Result<muse_core::DeleteResponse, _>| match result {
                Ok(_) => {
                    if ui.active_purpose_id.borrow().as_deref() == Some(deleted_id.as_str()) {
                        *ui.active_purpose_id.borrow_mut() = None;
                    }
                    if ui.purpose_editing.borrow().as_deref() == Some(deleted_id.as_str()) {
                        close_purpose_form(&ui);
                    }
                    ui.purpose_status.set_text(&format!("目的「{name}」已删除。"));
                    append_log(&ui, LogLevel::Success, &format!("抽卡目的「{name}」已删除"));
                    load_purposes(&ui);
                }
                Err(error) => {
                    *ui.purpose_delete_armed.borrow_mut() = None;
                    armed_button.set_label("删除");
                    ui.purpose_status.set_text(&format!("删除失败：{error}"));
                    append_log(&ui, LogLevel::Error, &format!("抽卡目的删除失败：{error}"));
                }
            }
        });
        return;
    }
    *armed = Some((id, button.clone()));
    drop(armed);
    button.set_label("确认删除");
    ui.purpose_status.set_text(&format!("将删除目的「{name}」及其词条集合配置；再次点击「确认删除」执行。"));
}
/// 解除工作区目的删除确认态：复位按钮文案并清空登记（编辑/停用操作与列表重建都会调用）。
pub(crate) fn disarm_purpose_delete(ui: &Rc<Ui>) {
    if let Some((_, button)) = ui.purpose_delete_armed.borrow_mut().take() {
        button.set_label("删除");
    }
}

/// 打开新建模式目的表单：清空名称、清编辑态、词条列表不带预选，文案回到新建态。
pub(crate) fn open_purpose_form_create(ui: &Rc<Ui>) {
    *ui.purpose_editing.borrow_mut() = None;
    ui.purpose_name.set_text("");
    load_purpose_terms(ui, None);
    ui.purpose_save_btn.set_label("保存目的");
    ui.purpose_status.set_text("勾选至少一个词条后保存；重复勾选不会生效。");
    ui.purpose_revealer.set_reveal_child(true);
}

/// 打开编辑模式目的表单（验收③）：回填名称与词条勾选态（含已不在启用池的停用词条，
/// 保证 PUT 全量更新不丢配置），保存文案切「保存修改」。
pub(crate) fn open_purpose_form_edit(ui: &Rc<Ui>, purpose: &muse_core::Purpose) {
    disarm_purpose_delete(ui);
    *ui.purpose_editing.borrow_mut() = Some(purpose.id.clone());
    ui.purpose_name.set_text(&purpose.name);
    load_purpose_terms(ui, Some(purpose.term_ids.clone()));
    ui.purpose_save_btn.set_label("保存修改");
    ui.purpose_status.set_text("编辑为全量更新：保存后名称与词条集合整体替换为当前表单内容。");
    ui.purpose_revealer.set_reveal_child(true);
}

/// 收起目的表单并复位编辑态：保存按钮回到「保存目的」，下次展开即新建模式。
pub(crate) fn close_purpose_form(ui: &Rc<Ui>) {
    ui.purpose_revealer.set_reveal_child(false);
    *ui.purpose_editing.borrow_mut() = None;
    ui.purpose_save_btn.set_label("保存目的");
}

/// 工作区目的停用/启用（验收③）：PUT 全量保原名称/词条集合，仅翻转 enabled；
/// 停用选中目的时同步清空抽卡页选中态（停用目的不可抽卡）。
pub(crate) fn toggle_purpose_enabled(ui: &Rc<Ui>, id: String, enable: bool) {
    disarm_purpose_delete(ui);
    let Some(purpose) = ui.purposes_cache.borrow().iter().find(|purpose| purpose.id == id).cloned() else {
        ui.purpose_status.set_text("目的已不存在，请刷新后重试。");
        return;
    };
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.purpose_status.set_text(&error);
            return;
        }
    };
    let input = muse_core::PurposeInput {
        project_id: purpose.project_id.clone().unwrap_or_default(),
        name: purpose.name.clone(),
        description: purpose.description.clone(),
        enabled: enable,
        material_ids: purpose.term_ids.clone(),
    };
    ui.purpose_status.set_text(if enable { "正在启用目的…" } else { "正在停用目的…" });
    run_bg(move || client.update_purpose(&id, &input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Purpose, _>| match result {
            Ok(updated) => {
                let action = if updated.enabled { "启用" } else { "停用" };
                if !updated.enabled && ui.active_purpose_id.borrow().as_deref() == Some(updated.id.as_str()) {
                    *ui.active_purpose_id.borrow_mut() = None;
                }
                ui.purpose_status.set_text(&format!("目的「{}」已{}。", updated.name, action));
                append_log(&ui, LogLevel::Success, &format!("抽卡目的「{}」已{}", updated.name, action));
                load_purposes(&ui);
            }
            Err(error) => {
                ui.purpose_status.set_text(&format!("{}失败：{error}", if enable { "启用" } else { "停用" }));
                append_log(&ui, LogLevel::Error, &format!("抽卡目的停用/启用失败：{error}"));
            }
        }
    });
}

/// 重建后恢复此前选中目的（重载不丢抽卡条件）。点选 chip = 设定抽卡目的（与分类勾选互斥）。
pub(crate) fn render_draw_purposes(ui: &Rc<Ui>) {
    while let Some(child) = ui.purpose_groups.first_child() {
        ui.purpose_groups.remove(&child);
    }
    ui.scenes.borrow_mut().clear();
    if let Some(active) = ui.active_purpose_id.borrow().clone() {
        // 重建后旧 chip 引用失效：若当前选中目的仍在列表中，稍后由渲染结果恢复。
        *ui.active_pending_id.borrow_mut() = Some(active);
    }
    let active_project = ui.active_project.borrow().clone();
    ui.purpose_section_title.set_text("抽卡目的");
    ui.purpose_section_title.set_tooltip_text(Some("右上角所选项目下的抽卡目的；点选后按该目的抽卡"));
    let purposes = ui.purposes_cache.borrow().clone();
    let owned: Vec<&muse_core::Purpose> = match &active_project {
        Some((id, _)) => purposes.iter().filter(|purpose| purpose.project_id.as_deref() == Some(id.as_str())).collect(),
        None => Vec::new(),
    };
    let mut sorted = owned;
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    if sorted.is_empty() {
        // 空态按有无当前工程分别引导（0.4.0 顺序表述：先项目 → 再目的 → 抽卡）。
        let hint = gtk::Label::new(Some(if active_project.is_some() {
            "当前工程下暂无抽卡目的：点「管理目的 → ＋ 新建目的」为它勾选词条集合；也可先用素材分类抽卡。"
        } else {
            "尚未选择工程：请到「设置 → 新建工程」创建首个创作工程。"
        }));
        hint.add_css_class("dim-label");
        hint.set_wrap(true);
        ui.purpose_groups.append(&hint);
    } else {
        for purpose in sorted {
            ui.purpose_groups.append(&purpose_chip(ui, purpose));
        }
        // 重建后恢复此前选中的目的（重载不丢抽卡条件）。
        if let Some(active) = ui.active_pending_id.borrow().clone() {
            if let Some(chip) = ui.scenes.borrow().iter().find(|chip| chip.widget_name() == active).cloned() {
                chip.set_active(true);
            }
        }
    }
    *ui.active_pending_id.borrow_mut() = None;
}

/// 单个目的 chip：选中与分类勾选互斥；恢复选中时同步 active_purpose_id。
pub(crate) fn purpose_chip(ui: &Rc<Ui>, purpose: &muse_core::Purpose) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::with_label(&purpose.name);
    button.add_css_class("chip");
    button.set_hexpand(true);
    button.set_widget_name(&purpose.id);
    button.set_tooltip_text(Some(&format!("{} 个词条集合；点击后按该目的抽卡", purpose.term_ids.len())));
    let pid = purpose.id.clone();
    let name = purpose.name.clone();
    button.connect_toggled({
        let ui = ui.clone();
        move |toggled| {
            if toggled.is_active() {
                for other in ui.scenes.borrow().iter() {
                    if !std::ptr::eq(other.as_ptr(), toggled.as_ptr()) && other.is_active() {
                        other.set_active(false);
                    }
                }
                *ui.active_purpose_id.borrow_mut() = Some(pid.clone());
                for (_, category_button) in ui.categories.borrow().iter() {
                    category_button.set_active(false);
                }
                ui.status.set_text(&format!("已选择抽卡目的「{}」：将只从该目的的词条集合抽取。", name));
            } else if ui.active_purpose_id.borrow().as_deref() == Some(pid.as_str()) {
                *ui.active_purpose_id.borrow_mut() = None;
                ui.status.set_text("已取消目的：现在按分类抽卡。");
            }
        }
    });
    ui.scenes.borrow_mut().push(button.clone());
    button
}

/// 加载当前已选分类下的词条，供目的配置表单勾选（每次展开/切换分类刷新）。
/// preselect：编辑模式回填勾选态（验收③）——目的原有词条中已不在启用池的（停用词条）
/// 以受控勾选行保留，保证 PUT 全量更新不丢配置（服务端仅校验词条存在性与归属）。
pub(crate) fn load_purpose_terms(ui: &Rc<Ui>, preselect: Option<Vec<String>>) {
    while let Some(child) = ui.purpose_terms.first_child() {
        ui.purpose_terms.remove(&child);
    }
    let selected: Vec<String> = ui.categories.borrow().iter().filter(|(_, button)| button.is_active()).map(|(id, _)| id.clone()).collect();
    let categories: Vec<String> =
        if selected.is_empty() { ui.catalog.borrow().iter().take(1).map(|c| c.id.clone()).collect() } else { selected };
    if categories.is_empty() {
        ui.purpose_status.set_text("请先连接服务加载分类。");
        return;
    }
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.purpose_status.set_text(&error);
            return;
        }
    };
    let max_size = ui.limits.borrow().page_size_max.max(1);
    run_bg(
        move || {
            let mut rows = Vec::new();
            for category in categories {
                // 仅列启用词条（V12）：停用词条不应再被新目的引用；size 取服务端每页上限，一页覆盖整个分类。
                if let Ok(page) = client.materials_page(Some(&category), None, Some("ENABLED"), "recent", 1, max_size) {
                    for item in page.items {
                        rows.push((item.id, format!("{} · {}", category, item.name)));
                    }
                }
            }
            rows
        },
        {
            let ui = ui.clone();
            move |rows: Vec<(String, String)>| {
                // 原有词条中不在启用池的部分（如已被停用）：单独成行并保持勾选，保存时随全量更新保留。
                let missing: Vec<String> = match &preselect {
                    Some(ids) => ids.iter().filter(|id| !rows.iter().any(|(row_id, _)| row_id == *id)).cloned().collect(),
                    None => Vec::new(),
                };
                let total = rows.len() + missing.len();
                for (id, label) in rows {
                    let check = gtk::CheckButton::with_label(&label);
                    check.set_widget_name(&id);
                    if preselect.as_ref().map(|ids| ids.iter().any(|pid| pid == &id)).unwrap_or(false) {
                        check.set_active(true);
                    }
                    ui.purpose_terms.append(&check);
                }
                for id in &missing {
                    let check = gtk::CheckButton::with_label(&format!("（已停用词条）{id}"));
                    check.set_widget_name(id);
                    check.set_active(true);
                    ui.purpose_terms.append(&check);
                }
                let carry_note =
                    if missing.is_empty() { String::new() } else { format!("；另保留 {} 个已停用词条引用", missing.len()) };
                ui.purpose_status.set_text(&format!("勾选至少一个词条后保存；共 {total} 个候选项{carry_note}。"));
            }
        },
    );
}

/// 保存目的（P1 验收③：新建/编辑共用一件表单）：编辑模式（purpose_editing = Some(id)）走
/// update_purpose 全量更新——归属与启用态保持原值（归属不可变由服务端校验，启停走专门操作）；
/// 新建模式归属当前工程（创作工程）。收集勾选词条（顺序稳定、CheckButton 天然去重），校验后调用服务端。
pub(crate) fn save_purpose(ui: &Rc<Ui>) {
    let name = ui.purpose_name.text().trim().to_string();
    if name.is_empty() {
        ui.purpose_status.set_text("目的名称不能为空。");
        return;
    }
    let project_id = ui.active_project.borrow().clone().map(|(id, _)| id).unwrap_or_default();
    if project_id.is_empty() {
        ui.purpose_status.set_text("请先在「设置」页新建创作工程，再定义抽卡目的。");
        return;
    }
    let mut ids = Vec::new();
    let mut child = ui.purpose_terms.first_child();
    while let Some(widget) = child {
        if let Ok(check) = widget.clone().downcast::<gtk::CheckButton>() {
            if check.is_active() {
                ids.push(check.widget_name().to_string());
            }
        }
        child = widget.next_sibling();
    }
    if ids.is_empty() {
        ui.purpose_status.set_text("请至少勾选一个词条。");
        return;
    }
    // The server rejects a purpose that links more terms than purpose.terms.max allows (MuseService.validatedTerms),
    // so the client checks the same limit before sending the request.
    let terms_max = ui.limits.borrow().purpose_terms_max;
    if ids.len() > terms_max as usize {
        ui.purpose_status.set_text(&format!("单个抽卡目的最多关联 {terms_max} 个词条（当前 {} 个）：请减少勾选后再保存。", ids.len()));
        return;
    }
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.purpose_status.set_text(&error);
            return;
        }
    };
    if let Some(edit_id) = ui.purpose_editing.borrow().clone() {
        // 编辑模式：PUT 全量更新；目标失效（已被删除）时复位表单为新建模式，不静默改建。
        let Some(existing) = ui.purposes_cache.borrow().iter().find(|purpose| purpose.id == edit_id).cloned() else {
            close_purpose_form(ui);
            ui.purpose_status.set_text("编辑目标已不存在（可能已被删除）：表单已复位为新建模式。");
            return;
        };
        let input = muse_core::PurposeInput {
            project_id: existing.project_id.clone().unwrap_or(project_id),
            name,
            description: existing.description.clone(),
            enabled: existing.enabled,
            material_ids: ids,
        };
        ui.purpose_status.set_text("正在保存修改…");
        run_bg(move || client.update_purpose(&edit_id, &input), {
            let ui = ui.clone();
            move |result: Result<muse_core::Purpose, _>| match result {
                Ok(purpose) => {
                    close_purpose_form(&ui);
                    ui.purpose_status.set_text(&format!("目的「{}」已更新（{} 个词条）。", purpose.name, purpose.term_ids.len()));
                    append_log(&ui, LogLevel::Success, &format!("抽卡目的「{}」已更新", purpose.name));
                    load_purposes(&ui);
                }
                Err(error) => ui.purpose_status.set_text(&format!("保存失败：{error}")),
            }
        });
        return;
    }
    let input = muse_core::PurposeInput { project_id, name, description: None, enabled: true, material_ids: ids };
    ui.purpose_status.set_text("正在保存目的…");
    run_bg(move || client.create_purpose(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Purpose, _>| match result {
            Ok(purpose) => {
                ui.purpose_status.set_text(&format!("目的「{}」已保存（{} 个词条）。", purpose.name, purpose.term_ids.len()));
                ui.purpose_name.set_text("");
                load_purposes(&ui);
                // 项目页已装配时刷新项目卡（purpose_count 与工作区目的列表随之更新）。
            }
            Err(error) => ui.purpose_status.set_text(&format!("保存失败：{error}")),
        }
    });
}

pub(crate) fn build_purpose_card() -> PurposeCard {
    // 抽卡目的区（0.4.0）：项目已在右上角选择，页面不再重复项目名——只列当前工程下的
    // 抽卡目的（按当前工程静默过滤），点选 chip 即按该目的抽卡（与分类勾选互斥）。
    // 管理目的面板（项目工作台移除后迁入抽卡页，2026-12-06）：默认收起的折叠面板，
    // 承载目的列表 + 行内编辑/停用/删除 + 新建表单（原项目工作台职责）。
    let purpose_manage_toggle = gtk::Button::with_label("管理目的 ▾");
    let purpose_manage_revealer = gtk::Revealer::new();
    let purpose_manage_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let purpose_revealer = gtk::Revealer::new();
    let purpose_name = gtk::Entry::new();
    // The purpose name limit comes from the server (purpose.name.max.length). This card is built before the
    // service is connected, so the conservative default is used here and apply_bootstrap replaces it with the
    // value the server actually sent once the bootstrap arrives.
    let purpose_name_max = crate::ui::Limits::default().purpose_name_max_length;
    purpose_name.set_max_length(purpose_name_max as i32);
    let purpose_terms = gtk::Box::new(gtk::Orientation::Vertical, 4);
    crate::ui_shortcuts::accessible_name(&purpose_name, "目的名称");
    let purpose_save_btn = gtk::Button::with_label("保存目的");
    let purpose_status = gtk::Label::new(None);
    let purpose_section = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_section.add_css_class("purpose-subpanel");
    let purpose_section_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let purpose_section_title = gtk::Label::new(Some("抽卡目的"));
    purpose_section_title.add_css_class("config-label");
    purpose_section_title.set_halign(gtk::Align::Start);
    purpose_section_title.set_hexpand(true);
    purpose_section_head.append(&purpose_section_title);
    purpose_manage_toggle.add_css_class("tool-btn");
    purpose_manage_toggle.set_tooltip_text(Some("管理当前工程下的抽卡目的：新建、编辑、停用、删除"));
    purpose_section_head.append(&purpose_manage_toggle);
    let purpose_groups = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_section.append(&purpose_section_head);
    purpose_section.append(&purpose_groups);
    purpose_manage_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    purpose_manage_revealer.set_reveal_child(false);
    let manage_body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    manage_body.add_css_class("panel-card");
    let manage_new = gtk::Button::with_label("＋ 新建目的");
    manage_new.add_css_class("btn-soft");
    manage_new.set_tooltip_text(Some("为当前工程新建抽卡目的：勾选词条集合后保存"));
    manage_new.set_halign(gtk::Align::Start);
    manage_body.append(&manage_new);
    manage_body.append(&purpose_manage_list);
    purpose_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    purpose_revealer.set_reveal_child(false);
    let purpose_form = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_form.add_css_class("panel-card");
    purpose_name.set_width_chars(10);
    purpose_name.set_hexpand(true);
    purpose_form.append(&purpose_name);
    let terms_scroll = gtk::ScrolledWindow::new();
    terms_scroll.set_child(Some(&purpose_terms));
    terms_scroll.set_min_content_height(150);
    terms_scroll.set_max_content_height(240);
    terms_scroll.set_width_request(240);
    purpose_form.append(&terms_scroll);
    purpose_save_btn.add_css_class("btn-primary");
    purpose_form.append(&purpose_save_btn);
    purpose_status.set_text("勾选至少一个词条后保存；重复勾选不会生效。");
    purpose_status.set_wrap(true);
    purpose_status.set_max_width_chars(24);
    purpose_status.set_halign(gtk::Align::Start);
    purpose_form.append(&purpose_status);
    purpose_revealer.set_child(Some(&purpose_form));
    manage_body.append(&purpose_revealer);
    purpose_manage_revealer.set_child(Some(&manage_body));
    purpose_section.append(&purpose_manage_revealer);

    PurposeCard {
        purpose_section_title,
        purpose_groups,
        purpose_revealer,
        purpose_name,
        purpose_terms,
        purpose_status,
        purpose_manage_toggle,
        purpose_manage_revealer,
        purpose_manage_list,
        purpose_save_btn,
        manage_new,
        purpose_section,
    }
}

/// 抽卡目的卡（分组卡 A）：目的 chips 区 + 管理目的折叠面板（列表/编辑/停用/删除/新建）。
/// 2026-12-07 自 build() 切出（规则 22 控件群第四刀）——返回 PurposeCard 构件包。
pub(crate) struct PurposeCard {
    pub(crate) purpose_section_title: gtk::Label,
    pub(crate) purpose_groups: gtk::Box,
    pub(crate) purpose_revealer: gtk::Revealer,
    pub(crate) purpose_name: gtk::Entry,
    pub(crate) purpose_terms: gtk::Box,
    pub(crate) purpose_status: gtk::Label,
    pub(crate) purpose_manage_toggle: gtk::Button,
    pub(crate) purpose_manage_revealer: gtk::Revealer,
    pub(crate) purpose_manage_list: gtk::Box,
    pub(crate) purpose_save_btn: gtk::Button,
    pub(crate) manage_new: gtk::Button,
    pub(crate) purpose_section: gtk::Box,
}
