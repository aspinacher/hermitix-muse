#!/bin/sh
# pre-push hook：推送前自动跑 verify-muse 六步门禁（2026-12-08 立，对标 husky/优秀项目 pre-push 惯例）
# 依赖：scripts/verify-muse.ps1 + artifacts/run-gate.ps1
# 跳过：git push --no-verify（应急通道，用后必须在下一轮补跑门禁）

echo "→ pre-push 门禁（约 45s）..."
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(git rev-parse --show-toplevel)/artifacts/run-gate.ps1"
HOOK_EXIT=$?
if [ $HOOK_EXIT -ne 0 ]; then
  echo "✗ pre-push 门禁未通过（exit=$HOOK_EXIT），推送已取消（--no-verify 可跳过，但须补跑）" >&2
  exit 1
fi
echo "✓ pre-push 门禁通过"
exit 0