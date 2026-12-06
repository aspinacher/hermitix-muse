"""安全核查整合脚本：鉴权/路径/方法/大小/参数校验 + SQL 注入载荷 + 复现一致性。
结果写入 security-cases.json（UTF-8），每项含用例名、预期、实际、是否符合预期。
"""
import json, subprocess, sys, urllib.request, urllib.error

BASE = "http://127.0.0.1:18901"
TOK = {"Authorization": "Bearer loadtest-token"}
results = []

def curl(args):
    return subprocess.run(["curl", "-s", "-m", "10", "-w", "\n%{http_code}"] + args,
                          capture_output=True, text=True, encoding="utf-8", errors="replace").stdout

def record(case, expect, ok, detail):
    results.append({"case": case, "expect": expect, "ok": ok, "detail": detail})
    print(("PASS " if ok else "FAIL ") + case, "|", json.dumps(detail, ensure_ascii=False)[:220])

def body_of(resp):
    parts = resp.rsplit("\n", 1)
    return parts[0] if len(parts) == 2 else resp
def code_of(resp):
    parts = resp.rsplit("\n", 1)
    return parts[1] if len(parts) == 2 and parts[-1].isdigit() else "?"

# ── 1. 鉴权 ─────────────────────────────────────────────
r = curl(["-X", "GET", BASE + "/api/muse/bootstrap"])                      # 无 Token
record("GET /bootstrap 无 Token => 401", "401", code_of(r) == "401",
       {"http": code_of(r), "body": body_of(r)[:120]})
r = curl(["-X", "GET", "-H", "Authorization: Bearer wrong-token", BASE + "/api/muse/bootstrap"])
record("GET /bootstrap 错误 Token => 401", "401", code_of(r) == "401",
       {"http": code_of(r), "body": body_of(r)[:120]})
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/health"])  # 健康检查免鉴权
record("GET /health 免鉴权 => 200", "200", code_of(r) == "200", {"http": code_of(r)})

# ── 2. 方法限制与路径守卫 ─────────────────────────────
# materials/{id} 路由只放行 PUT/DELETE；GET/POST 等一律 405
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/materials/seed-character-16"])
record("GET /materials/{id} => 405（仅 PUT/DELETE 放行）", "405", code_of(r) == "405",
       {"http": code_of(r), "body": body_of(r)[:120]})
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "-d", "{}",
          BASE + "/api/muse/materials/seed-character-16"])
# 2026-12-07 更新：V12（词条状态）起 POST /materials/{id} 是状态切换动作（?action=disable/enable）的
# 合法方法——405 期望过期。当前语义：无 action 参数必须被业务层拒（400），且仅接受 disable/enable 两值。
record("POST /materials/{id} 无 action => 400（V12 状态切换的合法方法，缺参业务拒）", "400", code_of(r) == "400", {"http": code_of(r)})
# singlePathSegment：空白/多段 ID 一律 404（经 PUT/DELETE materials、GET draws 触发）
for method, bad_id, label in [("DELETE", "", "空 ID"), ("DELETE", "a/b", "多段 ID"),
                              ("PUT", "%20", "空白 ID"), ("GET", "a/b", "多段 ID(draws)")]:
    path = ("/api/muse/materials/" if method in ("DELETE", "PUT") else "/api/muse/draws/") + bad_id
    args = ["-X", method, "-H", "Authorization: Bearer loadtest-token", BASE + path]
    if method == "PUT":
        args += ["-H", "Content-Type: application/json", "-d", "{}"]
    r = curl(args)
    record(f"{method} /{path.split('/')[3]}/{label} => 404", "404", code_of(r) == "404",
           {"http": code_of(r), "body": body_of(r)[:100]})
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/draws/definitely-not-exist-9999"])
# 反枚举设计：不存在/无权访问统一 400 且消息混淆，不透露资源是否存在
record("GET /draws/不存在 ID => 400（反枚举：消息混淆存在性）", "400", code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:100]})

# ── 3. 方法限制（405）───────────────────────────────
r = curl(["-X", "DELETE", "-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/materials/seed-character-16"])
record("DELETE /materials/内置素材 => 400（业务规则：仅可删自有自定义素材）", "400",
       code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:120]})
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/bootstrap", "-X", "POST", "-d", "{}"])
record("POST /bootstrap => 405", "405", code_of(r) == "405", {"http": code_of(r)})

# ── 4. 请求体大小上限（413）───────────────────────────
big = json.dumps({"note": "x" * 2_100_000})
with open("big-body.json", "w", encoding="utf-8") as f:
    f.write(big)
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "--data-binary", "@big-body.json",
          BASE + "/api/muse/materials"])
record("POST /materials 超限请求体(2.1MB>2MB) => 413", "413", code_of(r) == "413",
       {"http": code_of(r), "body_bytes": len(big)})

# ── 5. 参数校验（400）────────────────────────────────
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "-d",
          '{"categories":[],"count":3}', BASE + "/api/muse/draws"])
record("POST /draws 空 categories => 400", "400", code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:160]})
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "-d",
          '{"categories":["nope"],"count":1}', BASE + "/api/muse/draws"])
record("POST /draws 未知分类 => 400", "400", code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:160]})
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "-d",
          '{"categories":["character"],"count":99}', BASE + "/api/muse/draws"])
record("POST /draws count 超上限(99>20) => 400", "400", code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:160]})
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "-d", 'not json', BASE + "/api/muse/draws"])
record("POST /draws 非法 JSON => 400", "400", code_of(r) == "400",
       {"http": code_of(r), "body": body_of(r)[:160]})

# ── 6. SQL 注入载荷：参数化安全存储 + 正常读取回显 ────
# 载荷名带 nonce，保证脚本可重复执行（同名唯一约束会拒绝重复创建，那本身是设计行为）
import os, time
nonce = f"{time.time_ns()}-{os.urandom(3).hex()}"
payload = {
    "category": "character",
    "name": f"x'); DROP TABLE muse_material; -- ({nonce})",
    "summary": "注入测试：Robert's; DELETE FROM muse_draw WHERE 1=1; -- 摘要文本需要足够长度以通过质量闸门校验，因此继续补充一些内容以满足最低字数要求。",
    "tags": ["t"],
}
with open("sqltest-run.json", "w", encoding="utf-8") as f:
    json.dump(payload, f, ensure_ascii=False)
r = curl(["-X", "POST", "-H", "Authorization: Bearer loadtest-token",
          "-H", "Content-Type: application/json", "--data-binary", "@sqltest-run.json",
          BASE + "/api/muse/materials"])
record("POST /materials 注入载荷被接受(200/201 且库表完好)", "200/201",
       code_of(r) in ("200", "201"),
       {"http": code_of(r), "body": body_of(r)[:160]})
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/materials?limit=1&keyword=DROP"])
record("GET /materials 检索含载荷素材可查回", "200",
       code_of(r) == "200" and "DROP TABLE" in body_of(r),
       {"http": code_of(r), "found_payload": "DROP TABLE" in body_of(r)})
r = curl(["-H", "Authorization: Bearer loadtest-token", BASE + "/api/muse/bootstrap"])
record("GET /bootstrap 库表仍正常(200 且分类齐全)", "200",
       code_of(r) == "200" and "character" in body_of(r), {"http": code_of(r)})

# ── 汇总 ──────────────────────────────────────────────
passed = sum(1 for x in results if x["ok"])
summary = {"total": len(results), "passed": passed, "failed": len(results) - passed,
           "all_passed": passed == len(results), "cases": results}
with open("security-cases.json", "w", encoding="utf-8") as f:
    json.dump(summary, f, ensure_ascii=False, indent=2)
print(f"\nSECURITY CASES: {passed}/{len(results)} passed")
sys.exit(0 if passed == len(results) else 1)