//! musectl 入口：解析参数 → 读配置 → 分发命令 → 统一错误摘要（stderr）与退出码。

mod cache;
mod cli;
mod commands;
mod config;
mod draw_offline;
mod outbox;
mod output;
mod output_offline;
mod run_admin;
mod run_dryrun;
mod run_projects;
mod run_sync;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_offline;

use clap::CommandFactory;
use clap::FromArgMatches;
use cli::Cli;
use cli::Command;
use config::MuseConfig;
use std::process::ExitCode;

fn main() -> ExitCode {
    // 帮助末尾挂示例区块（成熟 CLI 惯例：after_help 给可复制示例，见 cli::EXAMPLES）。
    // 用 Cli::command() 链式追加而非 derive 属性——derive 的属性参数要求常量表达式，
    // 而示例清单要保持「结构化单一真源 + 可被测试逐条验证可解析」。
    let matches = Cli::command().after_help(cli::examples_help()).get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());

    // shell 补全（不需要配置文件，提前返回）
    if let Command::Completions { shell } = cli.command {
        let mut cmd = Cli::command();
        let bin_name = cmd.get_name().to_string();
        clap_complete::generate(shell, &mut cmd, bin_name, &mut std::io::stdout());
        return ExitCode::SUCCESS;
    }
    // 全局 --format json ⇒ 失败时 stderr 也输出 JSON 错误对象（机器可读契约：
    // 脚本能统一用 JSON.parse 消费成功与失败，不必为人读摘要另写解析器）。
    let machine_readable = cli.output.as_deref() == Some("json");
    let config_path = cli.config.clone().unwrap_or_else(config::default_config_path);
    let config = match MuseConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            if machine_readable {
                eprintln!("{}", error_json(None, &error.0, None, None, commands::EXIT_USAGE));
            } else {
                eprintln!("错误 {error}");
            }
            return ExitCode::from(commands::EXIT_USAGE as u8);
        }
    };
    match commands::run(cli, config) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            if machine_readable {
                eprintln!(
                    "{}",
                    error_json(error.code, &error.message, error.trace_id.as_deref(), error.suggestion.as_deref(), error.exit_code)
                );
            } else {
                // stderr 单行摘要：错误码/退出码/traceId，供脚本分支判断（设计文档 §3.2）
                let mut line =
                    format!("错误[{}] {}", error.code.map(|value| value.to_string()).unwrap_or_else(|| "-".into()), error.message);
                if let Some(trace_id) = &error.trace_id {
                    line.push_str(&format!(" traceId={trace_id}"));
                }
                line.push_str(&format!("（退出码 {}）", error.exit_code));
                // 下一步建议（结构化字段）：每次失败都给出可执行动作，不让用户只看到「失败了」。
                if let Some(suggestion) = &error.suggestion {
                    line.push_str(&format!(" 建议：{suggestion}"));
                }
                eprintln!("{line}");
            }
            ExitCode::from(error.exit_code as u8)
        }
    }
}

/// 机器可读错误对象（`--format json` 时输出到 stderr）：
/// 字段与服务端信封同构（code/message/traceId），另加 CLI 专属的 exitCode 与 suggestion。
/// code 为 null 表示「非服务端业务错误」（本地用法错/连接错），与人类摘要里的 `-` 对应。
fn error_json(code: Option<i64>, message: &str, trace_id: Option<&str>, suggestion: Option<&str>, exit_code: i32) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "code": code,
        "message": message,
        "traceId": trace_id,
        "suggestion": suggestion,
        "exitCode": exit_code,
    }))
    // The fallback must still carry the same field set as the documented contract (code/message/traceId/
    // suggestion/exitCode); a script that reads a missing field would otherwise see an inconsistent shape.
    .unwrap_or_else(|_| {
        format!(
            "{{\"code\":{},\"message\":{},\"traceId\":{},\"suggestion\":{},\"exitCode\":{}}}",
            code.map(|value| value.to_string()).unwrap_or_else(|| "null".to_string()),
            serde_json::to_string(message).unwrap_or_else(|_| "\"\"".to_string()),
            trace_id.map(|value| serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())).unwrap_or_else(|| "null".to_string()),
            suggestion
                .map(|value| serde_json::to_string(value).unwrap_or_else(|_| "null".to_string()))
                .unwrap_or_else(|| "null".to_string()),
            exit_code
        )
    })
}
