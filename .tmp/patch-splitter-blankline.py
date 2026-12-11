from pathlib import Path

path = Path('scripts/split-oversized-docs.py')
text = path.read_text(encoding='utf-8')

old = '''def boundary_levels(lines: list[str]) -> list[int]:
    """Indices of candidate cut points: headings first, then list items."""
    out: list[int] = []
    for index, line in enumerate(lines):
        if line.startswith("## ") or line.startswith("### ") or line.startswith("- "):
            out.append(index)
    return out
'''

new = '''def boundary_levels(lines: list[str]) -> list[int]:
    """Indices of candidate cut points, from the finest structure to the coarsest.

    Headings and list items are the natural boundaries; a blank line is the last-resort boundary because it never
    breaks a table, a list or a paragraph in half. Without the blank-line fallback a document whose oversized part
    consists only of table rows (tables have no list items and their rows must not be separated) could not be split
    at all, and the recursive refinement had nothing left to cut.
    """
    out: list[int] = []
    for index, line in enumerate(lines):
        if line.startswith("## ") or line.startswith("### ") or line.startswith("- "):
            out.append(index)
    for index, line in enumerate(lines):
        if line.strip() == "":
            out.append(index)
    # Keep the cut points unique and in document order.
    seen: set[int] = set()
    ordered: list[int] = []
    for index in sorted(out):
        if index not in seen:
            seen.add(index)
            ordered.append(index)
    return ordered
'''

if old not in text:
    raise SystemExit('OLD BLOCK NOT FOUND')

path.write_text(text.replace(old, new), encoding='utf-8')
print('boundary_levels now falls back to blank lines')
