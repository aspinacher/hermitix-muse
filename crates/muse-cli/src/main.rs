//! musectl 入口：解析参数 → 读配置 → 分发命令 → 统一错误摘要（stderr）与退出码。

mod cache;
mod cli;
mod commands;
mod draw_offline;
mod run_admin;
mod output_offline;
mod config;
mod output;
#[cfg(test)]
mod tests;

use clap::Parser;
use cli::Cli;
use config::MuseConfig;
use std::process::ExitCode;
use clap::CommandFactory;
use cli::Command;

fn main() -> ExitCode {
    let cli = Cli::parse();

    // shell 补全（不需要配置文件，提前返回）
    if let Command::Completions { shell } = cli.command {
        let mut cmd = Cli::command();
        let bin_name = cmd.get_name().to_string();
        clap_complete::generate(shell, &mut cmd, bin_name, &mut std::io::stdout());
        return ExitCode::SUCCESS;
    }
    let config_path = cli
        .config
        .clone()
        .unwrap_or_else(config::default_config_path);
    let config = match MuseConfig::load(&config_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("错误 {error}");
            return ExitCode::from(commands::EXIT_USAGE as u8);
        }
    };
    match commands::run(cli, config) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            // stderr 单行摘要：错误码/退出码/traceId，供脚本分支判断（设计文档 §3.2）
            let mut line = format!(
                "错误[{}] {}",
                error.code.map(|value| value.to_string()).unwrap_or_else(|| "-".into()),
                error.message
            );
            if let Some(trace_id) = &error.trace_id {
                line.push_str(&format!(" traceId={trace_id}"));
            }
            line.push_str(&format!("（退出码 {}）", error.exit_code));
            eprintln!("{line}");
            ExitCode::from(error.exit_code as u8)
        }
    }
}