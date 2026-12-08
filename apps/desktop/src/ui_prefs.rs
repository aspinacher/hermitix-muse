//! 词条偏好域（V9）：归属目的/分类下拉刷新、偏好列表装载、启用切换、删除、页内表单保存。
//! 2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）；ui.rs 经 use 引用，原位置留指针。

use std::rc::Rc;

use gtk::prelude::*;

use crate::run_bg;
use crate::ui::Ui;
use crate::ui_shell::client;
/// 偏好归属目的下拉：全局哨兵 * + 服务端目的（label 带项目前缀，一个项目下可有多个目的）。
pub(crate) fn refresh_pref_purposes(ui: &Rc<Ui>) {
    let project_names: std::collections::HashMap<String, String> =
        ui.project_ids.borrow().iter().map(|(id, name)| (id.clone(), name.clone())).collect();
    let rows: Vec<(String, String)> = std::iter::once(("*".to_string(), "全局（跨目的）".to_string()))
        .chain(
            client(ui)
                .ok()
                .and_then(|client| client.purposes().ok())
                .map(|purposes| {
                    purposes
                        .into_iter()
                        .map(|purpose| {
                            let label = match purpose.project_id.as_deref().and_then(|id| project_names.get(id)) {
                                Some(project) => format!("{} / {}", project, purpose.name),
                                None => purpose.name.clone(),
                            };
                            (purpose.id.clone(), label)
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )
        .collect();
    let labels: Vec<&str> = rows.iter().map(|(_, name)| name.as_str()).collect();
    ui.pref_purpose.set_model(Some(&gtk::StringList::new(&labels)));
    *ui.pref_purpose_ids.borrow_mut() = rows;
}

/// 偏好作用分类下拉：来自 bootstrap 的目录（表单打开时刷新）。
pub(crate) fn refresh_pref_categories(ui: &Rc<Ui>) {
    let catalog = ui.catalog.borrow();
    let labels: Vec<String> = catalog.iter().map(|category| category.label.clone()).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    ui.pref_category.set_model(Some(&gtk::StringList::new(&refs)));
    *ui.pref_category_ids.borrow_mut() = catalog.iter().map(|category| category.id.clone()).collect();
}

/// 加载偏好表单勾选词条：按当前所选分类（每次展开/切换分类刷新）。
pub(crate) fn load_pref_terms(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_terms.first_child() {
        ui.pref_terms.remove(&child);
    }
    let index = ui.pref_category.selected() as usize;
    let Some(category) = ui.pref_category_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请先连接服务加载分类。");
        return;
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let max_size = ui.limits.borrow().page_size_max.max(1);
    let category_label = category.clone();
    // 仅列启用词条（V12）：停用词条不再作为偏好白名单候选；size 取服务端每页上限，一页覆盖整个分类。
    run_bg(move || client.materials_page(Some(&category), None, Some("ENABLED"), "recent", 1, max_size), {
        let ui = ui.clone();
        move |rows: Result<muse_core::MaterialPage, _>| match rows {
            Ok(page) => {
                let total = page.items.len();
                for item in page.items {
                    let check = gtk::CheckButton::with_label(&format!("{} · {}", category_label, item.name));
                    check.set_widget_name(&item.id);
                    ui.pref_terms.append(&check);
                }
                ui.pref_status.set_text(&format!("共 {total} 个候选项；勾选词条与标签规则可并存（取并集）。"));
            }
            Err(error) => ui.pref_status.set_text(&format!("词条加载失败：{error}")),
        }
    });
}

/// 从服务端装载偏好列表：每行启用开关 + 删除按钮，行名携带模式与范围。
pub(crate) fn load_preferences(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_list.first_child() {
        ui.pref_list.remove(&child);
    }
    ui.preferences.borrow_mut().clear();
    let Some(client) = client(ui).ok() else {
        return;
    };
    run_bg(move || client.preferences(None), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Preference>, _>| match result {
            Ok(preferences) => {
                let empty = preferences.is_empty();
                let active = preferences.iter().filter(|item| item.enabled).count();
                ui.pref_summary_label.set_text(&if empty {
                    "高级筛选 · 词条偏好（未配置）".to_string()
                } else {
                    format!("高级筛选 · 词条偏好（{active} 条生效 / 共 {} 条）", preferences.len())
                });
                for preference in preferences {
                    let mode_name = match preference.mode.as_str() {
                        "whitelist" => "白名单",
                        "exclude" => "排除",
                        "weight" => "权重",
                        _ => preference.mode.as_str(),
                    };
                    let scope_name = if preference.scope == "global" {
                        "全局".to_string()
                    } else {
                        format!("分类·{}", preference.category.clone().unwrap_or_default())
                    };
                    let enabled = preference.enabled;
                    let check = gtk::CheckButton::with_label(&format!("{}（{}·{}）", preference.name, mode_name, scope_name));
                    check.set_active(enabled);
                    check.set_widget_name(&preference.id);
                    check.set_tooltip_text(Some(if enabled { "已启用；点击停用" } else { "已停用；点击启用" }));
                    {
                        let ui = ui.clone();
                        check.connect_toggled(move |toggled| toggle_preference(&ui, toggled));
                    }
                    let delete = gtk::Button::with_label("删");
                    delete.add_css_class("tool-btn");
                    delete.set_tooltip_text(Some("删除该偏好（两步确认）"));
                    delete.set_widget_name(&preference.id);
                    {
                        let ui = ui.clone();
                        delete.connect_clicked(move |button| delete_preference(&ui, button));
                    }
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    check.set_hexpand(true);
                    row.append(&check);
                    row.append(&delete);
                    ui.pref_list.append(&row);
                    ui.preferences.borrow_mut().push(preference);
                }
                if empty {
                    let hint = gtk::Label::new(Some("暂无偏好；点「＋ 偏好」创建白名单 / 排除 / 权重规则。"));
                    hint.add_css_class("dim-label");
                    hint.set_wrap(true);
                    ui.pref_list.append(&hint);
                }
            }
            Err(error) => ui.pref_status.set_text(&format!("偏好加载失败：{error}")),
        }
    });
}

/// 用当前行数据重建完整输入（整体替换语义），仅翻转 enabled；其余字段保持不变。
pub(crate) fn preference_input_from(row: &muse_core::Preference, enabled: bool) -> muse_core::PreferenceInput {
    muse_core::PreferenceInput {
        purpose_id: row.purpose_id.clone(),
        name: row.name.clone(),
        scope: row.scope.clone(),
        category: row.category.clone(),
        mode: row.mode.clone(),
        selector: row.selector.clone(),
        params: row.params.clone(),
        enabled,
        priority: row.priority,
        note: row.note.clone(),
    }
}

pub(crate) fn toggle_preference(ui: &Rc<Ui>, check: &gtk::CheckButton) {
    let id = check.widget_name().to_string();
    let enabled = check.is_active();
    let row = ui.preferences.borrow().iter().find(|row| row.id == id).cloned();
    let Some(row) = row else {
        return;
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let input = preference_input_from(&row, enabled);
    run_bg(move || client.update_preference(&id, &input), {
        let ui = ui.clone();
        let name = row.name.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(updated) => {
                ui.pref_status.set_text(&format!("偏好「{}」已{}。", updated.name, if updated.enabled { "启用" } else { "停用" }))
            }
            Err(error) => {
                ui.pref_status.set_text(&format!("切换失败：{error}"));
                load_preferences(&ui); // 失败即回读真实状态，避免界面与服务端漂移
                let _ = name;
            }
        }
    });
}

pub(crate) fn delete_preference(ui: &Rc<Ui>, button: &gtk::Button) {
    let id = button.widget_name().to_string();
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    run_bg(move || client.delete_preference(&id), {
        let ui = ui.clone();
        move |result: Result<muse_core::DeleteResponse, _>| match result {
            Ok(_) => {
                ui.pref_status.set_text("偏好已删除。");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("删除失败：{error}")),
        }
    });
}

/// 保存偏好：收集表单 → PreferenceInput → 服务端校验落库；错误信息直接显示在表单状态行。
pub(crate) fn save_preference(ui: &Rc<Ui>) {
    let name = ui.pref_name.text().trim().to_string();
    if name.is_empty() {
        ui.pref_status.set_text("偏好名称不能为空。");
        return;
    }
    let index = ui.pref_purpose.selected() as usize;
    let Some((purpose_id, _)) = ui.pref_purpose_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请选择偏好归属目的（或全局）。");
        return;
    };
    let global = ui.pref_scope.selected() == 1;
    let category = if global { None } else { ui.pref_category_ids.borrow().get(ui.pref_category.selected() as usize).cloned() };
    if !global && category.is_none() {
        ui.pref_status.set_text("分类内偏好必须选择分类；请先连接服务。");
        return;
    }
    let mode = ["whitelist", "exclude", "weight"][ui.pref_mode.selected().min(2) as usize];
    let mut entry_ids = Vec::new();
    let mut child = ui.pref_terms.first_child();
    while let Some(widget) = child {
        if let Ok(check) = widget.clone().downcast::<gtk::CheckButton>() {
            if check.is_active() {
                entry_ids.push(check.widget_name().to_string());
            }
        }
        child = widget.next_sibling();
    }
    let split_tags =
        |text: &str| -> Vec<String> { text.split([',', '，']).map(|tag| tag.trim().to_string()).filter(|tag| !tag.is_empty()).collect() };
    let include = split_tags(ui.pref_tags_include.text().as_str());
    let exclude = split_tags(ui.pref_tags_exclude.text().as_str());
    if entry_ids.is_empty() && include.is_empty() && exclude.is_empty() {
        ui.pref_status.set_text("选择器不能为空：请勾选词条或填写标签规则。");
        return;
    }
    let parse_weight = |text: &str| -> Result<Option<f64>, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        trimmed.parse::<f64>().map(Some).map_err(|_| format!("倍率必须是数字：{trimmed}"))
    };
    let params = if mode == "weight" {
        let boost = match parse_weight(ui.pref_boost.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        let decay = match parse_weight(ui.pref_decay.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        let cap = match parse_weight(ui.pref_cap.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        muse_core::PreferenceParams { strict: None, combine: None, boost, decay, cap }
    } else {
        muse_core::PreferenceParams { strict: Some(ui.pref_strict.is_active()), combine: None, boost: None, decay: None, cap: None }
    };
    let selector = muse_core::PreferenceSelector {
        entry_ids,
        tag_rule: if include.is_empty() && exclude.is_empty() { None } else { Some(muse_core::PreferenceTagRule { include, exclude }) },
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let input = muse_core::PreferenceInput {
        purpose_id,
        name,
        scope: if global { "global".into() } else { "category".into() },
        category,
        mode: mode.to_string(),
        selector,
        params,
        enabled: true,
        priority: 0,
        note: None,
    };
    ui.pref_status.set_text("正在保存偏好…");
    run_bg(move || client.create_preference(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(preference) => {
                ui.pref_status.set_text(&format!("偏好「{}」已保存并启用。", preference.name));
                ui.pref_name.set_text("");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("保存失败：{error}")),
        }
    });
}
