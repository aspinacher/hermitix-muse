//! 创作工程域（桌面端）：已归档工程列表 + 恢复入口。
//!
//! 需求 FUNC-01（Must）「创作工程管理：新建、归档/恢复」；审计 P1-6「归档/恢复无客户端入口」——
//! 服务端 archiveProject / restoreProject 已实现且在契约内，但桌面端无任何入口 ⇒
//! 用户误归档工程后无法在产品内恢复（只能绕过产品用 curl 调服务端）。
//!
//! 落点说明（2026-12-09）：2026-12-06 用户裁定移除「工程切换器 / 项目工作台」，工程切换与重命名
//! 不再提供界面入口；但**归档与恢复**是 FUNC-01 明确要求的 Must 能力，不在移除范围内。
//! 因此恢复入口落在**设置页**（与「新建工程」同卡，符合「新建走设置页」的既有裁定），
//! 只呈现已归档工程（不引入工程切换器，不违「工程切换不提供界面入口」）。
//!
//! 数据来源：ui_shell::load_projects 已把含 ARCHIVED 的全部工程载入 ui.projects_cache，
//! 且自动选择当前工程时会跳过 ARCHIVED —— 本模块只负责呈现与恢复动作，无需重复拉取。

use std::rc::Rc;

use crate::run_bg;
use crate::ui::LogLevel;
use crate::ui::Ui;
use crate::ui_shell::{append_log, client, load_projects, load_purposes};
use gtk::prelude::*;

/// 纯函数：筛出已归档工程（ARCHIVED）。抽成纯函数以便单测覆盖筛选口径——
/// 恢复入口只应对已归档工程可见，ACTIVE 工程不该出现在这里（否则会误导用户去「恢复」它）。
pub(crate) fn archived_projects(projects: &[muse_core::Project]) -> Vec<muse_core::Project> {
    projects.iter().filter(|project| project.status == "ARCHIVED").cloned().collect()
}
/// 渲染设置页「已归档工程」区块：每行一个工程名 + 目的数 + 恢复按钮。
/// 无已归档工程时给明确空态文案（不留空白让人猜是否加载失败）。
pub(crate) fn render_archived_projects(ui: &Rc<Ui>) {
    let container = &ui.settings_archived_box;
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    let archived = archived_projects(&ui.projects_cache.borrow());
    if archived.is_empty() {
        let label = gtk::Label::new(Some("（暂无已归档工程）"));
        label.add_css_class("dim-label");
        label.set_halign(gtk::Align::Start);
        container.append(&label);
        return;
    }
    for project in archived {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let name = gtk::Label::new(Some(&format!("{} · {} 个目的", project.name, project.purpose_count)));
        name.set_halign(gtk::Align::Start);
        name.set_hexpand(true);
        let restore = gtk::Button::with_label("恢复");
        restore.add_css_class("btn-soft");
        restore.set_tooltip_text(Some("恢复该工程：解除名下目的的冻结，可重新用于抽卡"));
        let target_id = project.id.clone();
        let ui = ui.clone();
        restore.connect_clicked(move |_| restore_project(&ui, &target_id));
        row.append(&name);
        row.append(&restore);
        container.append(&row);
    }
}

/// 恢复已归档工程：调用服务端 restore_project，成功后刷新工程/目的缓存。
/// 失败时把服务端错误原文显式落到设置页状态行与日志（不静默失败）。
pub(crate) fn restore_project(ui: &Rc<Ui>, id: &str) {
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.settings_status.set_text(&error);
            return;
        }
    };
    let id = id.to_string();
    run_bg(move || client.restore_project(&id), {
        let ui = ui.clone();
        move |result: Result<muse_core::Project, _>| match result {
            Ok(project) => {
                ui.settings_status.set_text(&format!("工程「{}」已恢复：名下目的解冻，可重新用于抽卡。", project.name));
                append_log(&ui, LogLevel::Success, &format!("工程「{}」已恢复", project.name));
                // 恢复后重载工程与目的缓存：当前工程选择逻辑会跳过 ARCHIVED，
                // 若恢复的是唯一 ACTIVE 工程，下一次 load_projects 会自动选中它。
                load_projects(&ui);
                load_purposes(&ui);
            }
            Err(error) => {
                ui.settings_status.set_text(&format!("恢复失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("恢复失败：{error}"));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::archived_projects;

    fn project(id: &str, status: &str) -> muse_core::Project {
        muse_core::Project {
            id: id.into(),
            name: format!("工程-{id}"),
            description: None,
            status: status.into(),
            purpose_count: 2,
            created_at: None,
            updated_at: None,
        }
    }

    /// 正例：只挑出 ARCHIVED 工程。
    #[test]
    fn archived_projects_selects_only_archived() {
        let projects = vec![project("a", "ACTIVE"), project("b", "ARCHIVED"), project("c", "ACTIVE")];
        let archived = archived_projects(&projects);
        assert_eq!(archived.len(), 1, "只应有 1 个已归档工程");
        assert_eq!(archived[0].id, "b");
    }

    /// 反例：没有已归档工程时返回空集（UI 据此给空态文案，不是报错）。
    #[test]
    fn archived_projects_returns_empty_when_none_archived() {
        let projects = vec![project("a", "ACTIVE")];
        assert!(archived_projects(&projects).is_empty());
        assert!(archived_projects(&[]).is_empty());
    }
}
