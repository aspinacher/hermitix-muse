import json, sys

def load(p):
    with open(p, "r", encoding="utf-8") as f:
        return json.load(f)

a = load("repro-run1.json")
b = load("repro-run2.json")

if a.get("code") != 0 or b.get("code") != 0:
    print("FAIL: non-zero code", a.get("code"), b.get("code"))
    sys.exit(1)

da, db = a["data"], b["data"]
checks = []
def chk(name, ok, detail):
    checks.append((name, ok, detail))

# 请求参数: categories=[character,weapon] count=3 => 3 个 group, 每组 2 卡
def groups_of(d):
    return [(g.get("index"), [(i.get("category"), i.get("name"), i.get("id"))
                               for i in g.get("items", [])]) for g in d.get("groups", [])]
ga, gb = groups_of(da), groups_of(db)

chk("group count == request count (3)", len(ga) == 3 and len(gb) == 3,
    {"run1": len(ga), "run2": len(gb)})
chk("group category/name/id sequence identical (同种子完全复现)", ga == gb,
    {"run1": [x[1] for x in ga], "run2": [x[1] for x in gb]})
chk("rendered content field identical", da.get("content") == db.get("content"),
    {"content_len_r1": len(da.get("content") or ""), "content_len_r2": len(db.get("content") or "")})
fa, fb = da.get("catalogFingerprint"), db.get("catalogFingerprint")
chk("catalogFingerprint identical", fa == fb,
    {"run1": (fa or "")[:16] + "...", "run2": (fb or "")[:16] + "..."})

# 同分类同次不重复
dup_found = []
for g in da.get("groups", []):
    names = [i.get("name") for i in g.get("items", [])]
    if len(names) != len(set(names)):
        dup_found.append((g.get("index"), names))
chk("no duplicate card within same category in one draw", not dup_found, dup_found or "3 groups x 2 categories checked")

# seed/algorithm 回显
chk("seed echoed back", da.get("seed") == 987654321 and db.get("seed") == 987654321,
    {"r1": da.get("seed"), "r2": db.get("seed")})
chk("algorithm == java-random-v1", da.get("algorithm") == "java-random-v1" and db.get("algorithm") == "java-random-v1",
    {"r1": da.get("algorithm"), "r2": db.get("algorithm")})

ok_all = True
for name, ok, detail in checks:
    ok_all = ok_all and ok
    print(("PASS " if ok else "FAIL ") + name, "|", json.dumps(detail, ensure_ascii=False))
print("RESULT:", "PASS" if ok_all else "FAIL")
sys.exit(0 if ok_all else 1)