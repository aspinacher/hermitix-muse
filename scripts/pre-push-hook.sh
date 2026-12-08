#!/bin/sh
# pre-push hook：推送前自动跑 verify-muse 门禁（2026-12-08 立，对标 husky/优秀项目 pre-push 惯例）
# 依赖：scripts/run-gate.ps1（入库资产）→ scripts/verify-muse.ps1；路径均由脚本自身位置推导，不写死绝对路径。
# 旧版依赖 artifacts/run-gate.ps1 —— artifacts/ 在 .gitignore 内且该文件未入库，干净克隆里 hook 必然失败（2026-12-08 修）。
# 跳过：git push --no-verify（应急通道，用后必须在下一轮补跑门禁）

echo "→ pre-push 门禁（约 45s）..."
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(git rev-parse --show-toplevel)/scripts/run-gate.ps1"
HOOK_EXIT=$?
if [ $HOOK_EXIT -ne 0 ]; then
  echo "✗ pre-push 门禁未通过（exit=$HOOK_EXIT），推送已取消（--no-verify 可跳过，但须补跑）" >&2
  exit 1
fi
echo "✓ pre-push 门禁通过"
exit 0