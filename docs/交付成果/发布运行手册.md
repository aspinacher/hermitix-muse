# 发布与回退说明

当前状态：0.3.0 已正式发布（Gitee Release id 1394247）；0.4.0 开发态。

## 一键发版

`scripts/release-muse.ps1` 把发版链收敛为一条命令（版本四处统一 → CHANGELOG 切段 → 门禁三连 → 提交/打 tag/推送 → G7 干净克隆复验 → 制品构建与 SHA-256 → Gitee Release 创建 + 制品附件上传 → 删旧 Release（只保留最新版策略）→ 制品冒烟）：

```powershell
$env:GITEE_TOKEN = '<私人令牌>'   # 令牌经环境变量或 -Token 传入，脚本不落盘
powershell -File scripts\release-muse.ps1 -Version 0.4.0          # 全链
powershell -File scripts\release-muse.ps1 -Version 0.4.0 -DryRun  # 干跑：跳过 push/tag/API/删旧
```

可选开关：`-SkipGates` / `-SkipG7` / `-SkipSmoke` / `-KeepOldReleases`。前置条件：工作区干净、CHANGELOG 存在 `[未发布]` 段且无目标版本段、四处版本一致（脚本会从旧版本统一 bump 并刷新双 Cargo.lock）。脚本不替换本地部署态进程，冒烟用独立随机端口内存库实例。

## 本地候选制品

- `server/target/hermitix-muse-server.jar`：由 `mvn -B package` 生成并实际启动验证。
- `apps/desktop/target/debug/hermitix-muse-desktop.exe`：由 `cargo build` 生成；仅验证构建，未做视觉验收。

发布前必须冻结源码和依赖、记录制品 SHA-256、完成 G6 专项评测及 G7 干净环境复验。生产部署必须替换默认令牌、评估数据库备份和日志中的网络错误信息。

## 停止与回退

- 本地测试由 `scripts/e2e-muse.ps1` 的 `finally` 终止其启动的精确 PID。
- 后续线上发布需保留上一完整版本组合（代码、迁移、素材、依赖和配置），先停止新版本流量，再按备份恢复数据库。
- 当前 0.1.0 为首个版本，没有已验证的旧版本回滚包，不能声称回滚演练已通过。
