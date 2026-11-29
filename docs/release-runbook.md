# 发布与回退说明

当前状态：仅完成本地开发验证，**未发布、未灰度、未部署生产**。

## 本地候选制品

- `server/target/hermitix-muse-server.jar`：由 `mvn -B package` 生成并实际启动验证。
- `apps/desktop/target/debug/hermitix-muse-desktop.exe`：由 `cargo build` 生成；仅验证构建，未做视觉验收。

发布前必须冻结源码和依赖、记录制品 SHA-256、完成 G6 专项评测及 G7 干净环境复验。生产部署必须替换默认令牌、评估数据库备份和日志中的网络错误信息。

## 停止与回退

- 本地测试由 `scripts/e2e-muse.ps1` 的 `finally` 终止其启动的精确 PID。
- 后续线上发布需保留上一完整版本组合（代码、迁移、素材、依赖和配置），先停止新版本流量，再按备份恢复数据库。
- 当前 0.1.0 为首个版本，没有已验证的旧版本回滚包，不能声称回滚演练已通过。
