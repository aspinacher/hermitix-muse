//! 创作工程管理命令域（CLI）：projects 的 list / create / archive / restore。
//!
//! 需求 FUNC-01（Must）「创作工程管理：新建、归档/恢复」；IFS-02 端点面含 projects（含归档/恢复）。
//! 2026-12-09 落地：服务端 archiveProject / restoreProject 已实现且在契约内，但此前 CLI 无
//! projects 子命令、桌面端无入口 ⇒ **归档/恢复对用户完全不可达**（误归档无法恢复）。
//!
//! 退出码契约与既有命令一致（commands.rs 单一真源）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝、5 服务端内部错误。

use crate::cli::{Cli, ProjectsArgs, ProjectsCommand};
use crate::commands::{api_error, build_client, resolve_human_json_format, resolved, CommandError, EXIT_OK};
use crate::config::MuseConfig;
use crate::output::{render_envelope, render_project, render_projects, CliFormat};
use muse_core::ProjectInput;

/// 创作工程管理：list / create / archive / restore。
pub(crate) fn run_projects(cli: &Cli, config: &MuseConfig, args: &ProjectsArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    match &args.command {
        ProjectsCommand::List { archived, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            let projects = client.projects().map_err(api_error)?;
            // --archived 只看已归档；缺省看全部（ACTIVE 与 ARCHIVED 都列出，恢复入口据此定位）。
            let visible: Vec<_> = projects.into_iter().filter(|project| (project.status == "ARCHIVED") == *archived).collect();
            let text = match format {
                CliFormat::Human => render_projects(&visible),
                _ => render_envelope(&visible, None),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        ProjectsCommand::Create { name, description, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            let input = ProjectInput { name: name.clone(), description: description.clone() };
            let project = client.create_project(&input).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_project(&project),
                _ => render_envelope(&project, None),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        ProjectsCommand::Archive { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            // 预览模式（--dry-run）：只报告将归档什么（及其冻结多少目的），**不发写请求**。
            if cli.dry_run {
                let preview = crate::run_dryrun::preview_archive_project(&client, id).map_err(api_error)?;
                let text = match format {
                    CliFormat::Human => preview.render(),
                    _ => render_envelope(&preview, None),
                };
                print!("{text}");
                return Ok(EXIT_OK);
            }
            let project = client.archive_project(id).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_project(&project),
                _ => render_envelope(&project, None),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        ProjectsCommand::Restore { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            let project = client.restore_project(id).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_project(&project),
                _ => render_envelope(&project, None),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
    }
}
