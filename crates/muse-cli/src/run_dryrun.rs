//! 破坏性命令的预览域（CLI，--dry-run）：只报告将发生的变更，**不执行**。
//!
//! 成熟实践依据（2026-12-09 联网调研）：
//!   * cli-agent-spec：`--dry-run` / `--apply` 两阶段是**近通用**约定，破坏性命令尤甚——
//!     agent 会先 `--dry-run` 再 mutating；
//!   * Kubernetes server-side dry-run：请求走完整 defaulting/validation/授权链但**保证不持久化**；
//!   * oneuptime「可信 dry-run 的窄契约」：① 无持久化变更 ② 用与执行相同的输入/授权/选择器
//!     ③ **说明未模拟的部分**；
//!   * Agent-First CLI 原则：结构化输出应带**机器可读的 danger 分类**（是否可逆、影响范围、
//!     影响资源数），让人与 agent 不必从散文里猜危险程度。
//!
//! 本实现的边界（诚实声明）：服务端**没有** dryRun 机制，故预览是**客户端侧**的——
//! 它读取当前可见状态、计算影响范围并输出预览，**不发任何写请求**；
//! 服务端写入校验、并发变更、级联影响**未被模拟**，输出里逐条说明。

use muse_client::{MuseClient, MuseClientError};
use muse_core::Material;

use crate::output::DryRunPreview;

/// 预览用的一次页大小：覆盖当前用户可见词条的上限（服务端 materials.page.size.max 默认 200）。
const PREVIEW_PAGE_SIZE: u32 = 200;

/// 在可见词条里定位目标 id。服务端无单条 GET 路由（读路径统一走 list），故按页查找。
/// 找不到时返回 None——预览会明确告知「目标不存在或不可见」，这本身是有价值的结论。
pub(crate) fn find_material(client: &MuseClient, id: &str) -> Result<Option<Material>, MuseClientError> {
    let page = client.materials_page(None, None, None, "recent", 1, PREVIEW_PAGE_SIZE)?;
    Ok(page.items.into_iter().find(|item| item.id == id))
}

/// 删除词条预览：删除**不可恢复**（danger=irreversible）。
pub(crate) fn preview_delete_material(client: &MuseClient, id: &str) -> Result<DryRunPreview, MuseClientError> {
    let target = find_material(client, id)?;
    let name = target.as_ref().map(|item| item.name.clone()).unwrap_or_else(|| "（不存在或不可见）".to_string());
    Ok(DryRunPreview {
        dry_run: true,
        action: "删除词条".to_string(),
        target: name,
        target_id: id.to_string(),
        danger_level: "irreversible".to_string(),
        scope: "该词条将从库中移除；若它曾被历史抽卡引用，历史记录保留但不可再抽到".to_string(),
        affected_count: 1,
        not_simulated: vec![
            "服务端删除前的写入校验与唯一键约束".to_string(),
            "删除后对历史抽卡记录与偏好的实际影响".to_string(),
            "并发变更（预览后到执行前目标可能已变）".to_string(),
        ],
    })
}

/// 停用词条预览：停用**可恢复**（随时启用即回到抽卡池，danger=reversible）。
pub(crate) fn preview_disable_material(client: &MuseClient, id: &str) -> Result<DryRunPreview, MuseClientError> {
    let target = find_material(client, id)?;
    let name = target.as_ref().map(|item| item.name.clone()).unwrap_or_else(|| "（不存在或不可见）".to_string());
    Ok(DryRunPreview {
        dry_run: true,
        action: "停用词条".to_string(),
        target: name,
        target_id: id.to_string(),
        danger_level: "reversible".to_string(),
        scope: "该词条将退出抽卡池（不再被抽到），可随时用 enable 恢复".to_string(),
        affected_count: 1,
        not_simulated: vec!["服务端状态写入校验".to_string(), "并发变更（预览后到执行前目标可能已变）".to_string()],
    })
}

/// 归档工程预览：归档**可恢复**（restore 解冻，danger=reversible）；名下目的会被冻结。
pub(crate) fn preview_archive_project(client: &MuseClient, id: &str) -> Result<DryRunPreview, MuseClientError> {
    let projects = client.projects()?;
    let target = projects.into_iter().find(|project| project.id == id);
    let name = target.as_ref().map(|project| project.name.clone()).unwrap_or_else(|| "（不存在或不可见）".to_string());
    let purposes = target.as_ref().map(|project| project.purpose_count).unwrap_or(0);
    Ok(DryRunPreview {
        dry_run: true,
        action: "归档创作工程".to_string(),
        target: name,
        target_id: id.to_string(),
        danger_level: "reversible".to_string(),
        scope: format!("该工程将归档，其名下 {purposes} 个抽卡目的被冻结（不可抽卡、不可增删改）；可用 restore 恢复"),
        affected_count: 1 + purposes,
        not_simulated: vec![
            "服务端归档前的写入校验".to_string(),
            "名下目的冻结后的实际抽卡行为差异".to_string(),
            "并发变更（预览后到执行前目标可能已变）".to_string(),
        ],
    })
}
