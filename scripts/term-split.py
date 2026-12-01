"""词条单一维度治理：把 V4 复合卡片拆分为原子维度词条。

规则（docs/词条单一维度治理.md 同源）：
- 一条词条 = 一张原卡的一个维度（命名/外观/性格/背景/能力/习惯/关系/标签）；
- 槽位文本按中文标点切分为原子值，summary 为原子值列表（不跨维度组合）；
- 每条原标签单独成词条（复合标签不允许）；
- 名称维度保留原 summary 作为该词条的唯一定义句。

用法：
  python scripts/term-split.py                 # 全量：生成清单与统计
  python scripts/term-split.py character        # 单类试点
"""
import csv
import json
import re
import sys
from pathlib import Path

SQL_PATH = Path(__file__).resolve().parent.parent / "server/src/main/resources/db/migration/V4__llm_seed_materials.sql"
OUT_DIR = Path(__file__).resolve().parent.parent / "artifacts/term-audit"

SLOTS = [
    ("appearance", "外观", "，。；"),
    ("personality", "性格", "，。；、"),
    ("background", "背景", "，。；"),
    ("abilities", "能力", "，。；、"),
    ("habits", "习惯", "，。；、"),
    ("relations", "关系", "，。；"),
]
DIM_NAME = "命名"
DIM_TAG = "标签"

# 历史人名后缀段 -> 维度（真实人物 name 常为「姓名，朝代+身份，字X，号Y」组合串）
NAME_SUFFIX_DIMS = {
    "字": "表字",
    "号": "别号",
    "名": "本名",
}

# 槽位内切分标点：顿号用于短词枚举（性格/能力/习惯），逗号与分号用于分句
SPLIT_CHARS = "，。；、"


def split_sql_values(block: str):
    """按 INSERT ... VALUES (...); 提取字段列表，处理引号内转义。"""
    body = block[block.index("VALUES") + 6 :].strip()
    if body.startswith("("):
        body = body[1:]
    if body.rstrip().endswith(");"):
        body = body.rstrip()[:-2]
    fields, cur, in_str, esc = [], "", False, False
    for ch in body:
        if in_str:
            if esc:
                cur += ch
                esc = False
            elif ch == "'":
                if cur.endswith("\\"):
                    cur += ch
                else:
                    in_str = False
                    cur += ch
            elif ch == "\\":
                cur += ch
                esc = True
            else:
                cur += ch
        else:
            if ch == "'":
                in_str = True
                cur += ch
            elif ch == ",":
                fields.append(cur.strip())
                cur = ""
            else:
                cur += ch
    fields.append(cur.strip())
    return [f[1:-1] if f.startswith("'") and f.endswith("'") else f for f in fields]


def parse_v4(sql_text: str):
    """解析 V4 迁移里的全部 muse_material 插入。"""
    rows = []
    for m in re.finditer(r"INSERT INTO muse_material[^;]*?\);", sql_text, re.S):
        fields = split_sql_values(m.group(0))
        if len(fields) < 17:
            continue
        rows.append(
            {
                "id": fields[0],
                "category": fields[1],
                "name": fields[2],
                "summary": fields[3],
                "source": fields[4],
                "tags": [t for t in (fields[6] or "").split(",") if t],
                "appearance": fields[9],
                "personality": fields[10],
                "background": fields[11],
                "abilities": fields[12],
                "habits": fields[13],
                "relations": fields[14],
            }
        )
    return rows


def atomize(text: str, split_chars: str = SPLIT_CHARS):
    """按标点切分为原子值；过短片段并入前一段；去除空项。"""
    if not text:
        return []
    parts = [p.strip(" ；;，,。") for p in re.split(f"[{split_chars}]", text)]
    parts = [p for p in parts if p]
    merged = []
    for p in parts:
        if merged and len(p) < 4:
            merged[-1] = merged[-1] + "，" + p
        else:
            merged.append(p)
    return [m for m in merged if len(m) >= 4 or (m and merged)]


def split_name(row: dict, terms: list):
    """历史人名重定义：组合 name 串拆为专有名 + 身份/表字/别号/本名维度词条。

    「辛弃疾，南宋词人、将领，字幼安，号稼轩。」
    -> 命名「辛弃疾」/ 身份「南宋词人、将领」/ 表字「幼安」/ 别号「稼轩」
    同维度多段（如「自号少陵野老」与「号X」）合并为一条词条，避免 name 重复。
    """
    raw = row["name"].strip()
    if row["category"] != "historical-figure" or "，" not in raw:
        return raw
    segs = [s.strip(" 。") for s in raw.split("，") if s.strip(" 。")]
    proper = segs[0]
    by_dim: dict[str, list[str]] = {}
    for seg in segs[1:]:
        hit = next((k for k in NAME_SUFFIX_DIMS if seg.startswith(k)), None)
        if hit:
            by_dim.setdefault(NAME_SUFFIX_DIMS[hit], []).append(seg[len(hit) :].strip("。 "))
        else:
            by_dim.setdefault("身份", []).append(seg)
    for dim, vals in by_dim.items():
        if not vals or not any(vals):
            continue
        terms.append(
            {
                "category": row["category"],
                "name": f"{proper} {dim}",
                "dimension": dim,
                "values": vals,
                "summary": f"{proper}的{dim}：" + "；".join(vals) + "。",
                "source_id": row["id"],
            }
        )
    return proper


def split_card(row: dict):
    """一张卡 -> 维度词条列表。"""
    terms = []
    proper = split_name(row, terms)
    terms.append(
        {
            "category": row["category"],
            "name": f"{proper} {DIM_NAME}",
            "dimension": DIM_NAME,
            "values": [row["summary"]] if row["summary"] else [],
            "summary": row["summary"],
            "source_id": row["id"],
        }
    )
    for slot, dim, splits in SLOTS:
        text = row.get(slot) or ""
        values = atomize(text, splits)
        if not values:
            continue
        joined = "；".join(values)
        terms.append(
            {
                "category": row["category"],
                "name": f"{proper} {dim}",
                "dimension": dim,
                "values": values,
                "summary": joined if len(joined) <= 220 else joined[:217] + "...",
                "source_id": row["id"],
            }
        )
    for tag in row["tags"]:
        terms.append(
            {
                "category": row["category"],
                "name": f"{proper} {DIM_TAG}·{tag}",
                "dimension": DIM_TAG,
                "values": [tag],
                "summary": f"{proper}的主题标签：{tag}。",
                "source_id": row["id"],
            }
        )
    return terms


def sql_literal(v):
    if v is None:
        return "NULL"
    return "'" + str(v).replace("'", "''") + "'"


BATCH = "v6-term-dim-20261201"


def write_migration(terms, path: Path):
    """生成 Flyway V6 迁移：以原子维度词条替换 V4 复合卡片批次。"""
    header = """-- 词条单一维度治理（0.4.0）：muse_material 的每张内置词条只表达一个单一维度。
-- 规则：原 V4「完整卡片」（一卡聚合命名/外观/性格/背景/能力/习惯/关系/标签多维度）
-- 拆分为原子词条——一卡一维一条，summary 为按标点切分后的原子值列表；
-- 历史人名组合串（「辛弃疾，南宋词人、将领，字幼安，号稼轩。」）拆为
-- 专有名 + 身份/表字/别号/本名维度词条；原 3 个主题标签逐条独立成词条。
-- 生成方式：python scripts/term-split.py --sql（数据不硬编码进 Java/Rust 代码）。
-- muse_vocab 原子词库（回退生成配置）与 muse_gen_template 模板表不在本迁移范围。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

DELETE FROM muse_material WHERE source = 'builtin';

INSERT INTO muse_material (id, category, name, summary, source, source_url, tags, owner_user_id, seed_batch, created_at, updated_at) VALUES
"""
    lines = [header]
    rows = []
    per_cat = {}
    for t in terms:
        per_cat[t["category"]] = per_cat.get(t["category"], 0) + 1
        seq = per_cat[t["category"]]
        rid = f"term-{t['category']}-{seq}"
        t["term_id"] = rid
        summary = t["summary"] or t["name"]
        if len(summary) > 220:
            summary = summary[:217] + "..."
        rows.append(
            f"({sql_literal(rid)}, {sql_literal(t['category'])}, {sql_literal(t['name'])}, "
            f"{sql_literal(summary)}, 'builtin', NULL, {sql_literal(t['dimension'])}, '', '{BATCH}', "
            f"TIMESTAMP '2026-01-01 00:00:00', NULL)"
        )
    lines.append(",\n".join(rows) + ";")
    path.write_text("\n".join(lines), encoding="utf-8")
    return len(rows)


def main():
    modes = []
    only = None
    for a in sys.argv[1:]:
        if a in ("--sql", "--csv"):
            modes.append(a)
        else:
            only = a
    sql_text = SQL_PATH.read_text(encoding="utf-8")
    rows = parse_v4(sql_text)
    if only:
        rows = [r for r in rows if r["category"] == only]
    all_terms = []
    for r in rows:
        all_terms.extend(split_card(r))

    # 唯一性与大小统计
    names = [t["name"] for t in all_terms]
    dup = {n for n in names if names.count(n) > 1}
    max_vals = max(len(t["values"]) for t in all_terms)
    over = [t["name"] for t in all_terms if len(t["summary"]) > 110]
    multi = [t["name"] for t in all_terms if len(t["values"]) > 4]

    print(f"原卡 {len(rows)} 张 -> 维度词条 {len(all_terms)} 条（均 {len(all_terms)//max(len(rows),1):.1f} 条/卡）")
    from collections import Counter

    dim_c = Counter(t["dimension"] for t in all_terms)
    print("维度分布:", dict(dim_c))
    print(f"name 重复: {len(dup)} 个；summary>110字: {len(over)} 条；原子值>4 的维度: {len(multi)} 条")
    if dup:
        print("  重复 name 示例:", list(dup)[:5])
    if multi:
        print("  多维值示例:", multi[:5])

    out = OUT_DIR / ("terms-pilot.json" if only else "terms-all.json")
    out.write_text(json.dumps(all_terms, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"写出: {out}")

    if "--sql" in modes:
        mig = Path(__file__).resolve().parent.parent / "server/src/main/resources/db/migration/V6__term_dimension_governance.sql"
        n = write_migration(all_terms, mig)
        print(f"V6 迁移: {mig}（{n} 条 INSERT）")
    if "--csv" in modes:
        csv_path = OUT_DIR / "terms.csv"
        with csv_path.open("w", encoding="utf-8-sig", newline="") as f:
            w = csv.writer(f)
            w.writerow(["分类", "词条名", "维度", "内容", "来源卡片id"])
            for t in all_terms:
                w.writerow([t["category"], t["name"], t["dimension"], t["summary"], t["source_id"]])
        print(f"清单 CSV: {csv_path}")


if __name__ == "__main__":
    main()