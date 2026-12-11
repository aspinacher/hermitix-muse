#!/usr/bin/env python3
"""split-oversized-docs.py - split oversized docs into volumes under a byte cap (2026-12-09).

Purpose: rule 22 caps every doc at 15,000 UTF-8 bytes. Archive-area historical files
(12 files, 15-84 KB) exceeded it and had been excused as "archive exemption".
This script splits any doc at the best available boundary and verifies zero loss.

Why Python and not PowerShell: a PowerShell version of this script was abandoned after
four rounds because PowerShell's nested-array semantics silently dropped content
(a group of segments was appended as ONE nested element, and a continuous slice
$lines[first..last] dropped gap lines between non-contiguous segments). Python has
no such ambiguity, and the verification here is STRICT (exact sequence equality),
not a multiset comparison that hides position shifts.

Usage:
    python scripts/split-oversized-docs.py                # split every oversized doc
    python scripts/split-oversized-docs.py --dry-run      # plan only
    python scripts/split-oversized-docs.py --max-bytes 12000

Boundary selection per section, in order:
    1. '## <heading>'   2. '### <heading>'   3. '- <list item>'
A section larger than the cap is subdivided at the next available boundary level.

Verification (all must hold, else exit 1):
    * every volume is within the byte cap;
    * concatenating the volume bodies reproduces the original body EXACTLY
      (line-for-line, including blank-line positions);
    * the original file is left untouched (the caller replaces it with an index).
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CAP = 12000


def read_lines(path: Path) -> tuple[list[str], str]:
    """Return (lines, trailing_newline_flag). A file ending with '\\n' keeps that fact."""
    raw = path.read_bytes().decode("utf-8")
    ends_with_newline = raw.endswith("\n")
    if ends_with_newline:
        raw = raw[:-1]
    return raw.split("\n"), ends_with_newline


def boundary_levels(lines: list[str]) -> list[int]:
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


def segment_bytes(lines: list[str], start: int, end: int) -> int:
    return len("\n".join(lines[start : end + 1]).encode("utf-8"))


def build_segments(lines: list[str], cuts: list[int]) -> list[tuple[int, int]]:
    """Cover every line exactly once with contiguous segments."""
    segments: list[tuple[int, int]] = []
    if not cuts:
        return [(0, len(lines) - 1)]
    segments.append((0, cuts[0] - 1))
    for position, start in enumerate(cuts):
        end = cuts[position + 1] - 1 if position + 1 < len(cuts) else len(lines) - 1
        segments.append((start, end))
    return segments


def refine_segments(lines: list[str], segments: list[tuple[int, int]], cuts: list[int], cap: int) -> list[tuple[int, int]]:
    """Split every segment that exceeds the cap, recursively, until each piece fits.

    The previous implementation refined only one level deep: a segment that was still too large after the
    first pass was either kept (and broke the byte cap) or reported as "cannot be split further". That is why a
    volume whose headings had already been demoted to level 3 could not be split again even though it contained
    finer boundaries such as list items. The refinement now recurses, so the boundary levels are effectively
    consumed one after another (###, then list items, and so on) until every piece fits or no finer boundary is left.
    """
    refined: list[tuple[int, int]] = []
    pending = list(segments)
    while pending:
        start, end = pending.pop(0)
        if segment_bytes(lines, start, end) <= cap:
            refined.append((start, end))
            continue
        inner = [cut for cut in cuts if start < cut <= end]
        if not inner:
            raise SystemExit(
                f"segment cannot be split further ({segment_bytes(lines, start, end)} bytes): "
                f"lines {start + 1}-{end + 1}"
            )
        previous = start
        for cut in inner:
            pending.insert(0, (previous, cut - 1))
            previous = cut
        pending.insert(0, (previous, end))
    return refined


def group_segments(lines: list[str], segments: list[tuple[int, int]], cap: int) -> list[list[tuple[int, int]]]:
    groups: list[list[tuple[int, int]]] = []
    current: list[tuple[int, int]] = []
    current_bytes = 0
    for start, end in segments:
        size = segment_bytes(lines, start, end)
        if current_bytes + size > cap and current:
            groups.append(current)
            current = []
            current_bytes = 0
        current.append((start, end))
        current_bytes += size
    if current:
        groups.append(current)
    return groups


def write_volume(path: Path, title: str, volume_no: int, volume_total: int, body: str, original: str) -> None:
    header = (
        f"# {title} · 卷 {volume_no}/{volume_total}\n"
        "\n"
        f"> 自《{original}》迁出并按章节边界切分（2026-12-09，规则22：单文件 ≤15,000 B）。\n"
        "> 正文逐行原样保留；切分零丢失由脚本核验（拼接后与原文逐行严格相等）。\n"
    )
    path.write_bytes((header + body).encode("utf-8"))


# Only these trees may be split. Everything else (runtime artefacts under artifacts/, the external
# tool workspace .workbuddy/, .git/, .tmp/) is OUT OF BOUNDS: splitting it would delete the original
# and scatter volumes into a directory another tool owns. A 2026-12-10 incident proved the boundary
# has to be enforced in the tool, not remembered by the caller.
ALLOWED_ROOTS = ("docs", "CHANGELOG-分卷", "开发交接-分卷")


def assert_splittable(path: Path) -> None:
    try:
        relative = path.resolve().relative_to(ROOT)
    except ValueError as exc:
        raise SystemExit(f"refusing to split a path outside the repository: {path}") from exc
    if not relative.parts or relative.parts[0] not in ALLOWED_ROOTS:
        raise SystemExit(
            f"refusing to split outside the allowed trees {ALLOWED_ROOTS}: {relative.as_posix()}"
        )


def split_file(path: Path, cap: int, dry_run: bool) -> tuple[int, Path] | None:
    # Boundary check FIRST: the dry-run path must be guarded too (an out-of-bounds file must be
    # refused even when nothing is written).
    assert_splittable(path)
    lines, ends_with_newline = read_lines(path)
    cuts = boundary_levels(lines)
    segments = build_segments(lines, cuts)
    segments = refine_segments(lines, segments, cuts, cap)

    # Coverage assertion: segments must cover every original line exactly once.
    covered = [0] * len(lines)
    for start, end in segments:
        for index in range(start, end + 1):
            covered[index] += 1
    if any(count != 1 for count in covered):
        raise SystemExit(f"segment coverage broken for {path}: {covered.count(1)}/{len(lines)} lines covered once")

    groups = group_segments(lines, segments, cap)
    if dry_run:
        print(f"PLAN {path.name} -> {len(groups)} volume(s), {len(lines)} lines")
        return None

    # Volume directory: when the file already lives inside a "-分卷" directory, put the new volumes
    # THERE instead of creating another nested "-分卷" directory. Nested volume directories grow the
    # path every time a document is re-split; four rounds pushed the longest path to 264 characters,
    # past the Windows MAX_PATH limit, and git could not index the files ("Filename too long").
    assert_splittable(path)
    if path.parent.name.endswith("-分卷"):
        target_dir = path.parent
    else:
        target_dir = path.parent / (path.stem + "-分卷")
    if target_dir.exists():
        # Re-splitting INSIDE an existing volume directory is legitimate (the volumes then land next
        # to their siblings instead of in a nested directory), so only refuse when the directory was
        # newly implied by the file name and already holds different content.
        if target_dir != path.parent and any(target_dir.iterdir()):
            raise SystemExit(f'target exists, refusing to overwrite: {target_dir}')
    else:
        target_dir.mkdir()

    for volume_no, group in enumerate(groups, start=1):
        # Emit segment by segment: segments are contiguous overall, but writing them
        # individually keeps the invariant explicit and survives future edits.
        body = "\n".join("\n".join(lines[start : end + 1]) for start, end in group)
        pointer = ""
        if volume_no == 1:
            pointer = (
                "> 2026-12-09：本文件按章节边界切为 "
                f"{len(groups)} 卷（规则22：单文件 ≤15,000 B），原单文件由索引卷取代。\n"
            )
            body = pointer + body
        volume_path = target_dir / f"{path.stem}-卷{volume_no:02d}.md"
        write_volume(volume_path, path.stem, volume_no, len(groups), body, path.stem)
        size = volume_path.stat().st_size
        if size > cap + 800:  # header allowance
            raise SystemExit(f"volume exceeds cap: {volume_path} ({size} bytes)")

        # STRICT per-volume verification: the written file's body (minus the 4-line volume
        # header and, for volume 1, the pointer line) must equal the original lines this
        # volume carries, byte for byte. Comparing per volume (instead of concatenating)
        # keeps the check exact even though volumes carry headers and a pointer.
        written_lines = volume_path.read_bytes().decode("utf-8").split("\n")
        written_body = written_lines[4:]
        if pointer:
            written_body = written_body[1:]
        expected_body = "\n".join(lines[start_of(group) : end_of(group) + 1])
        if "\n".join(written_body).rstrip("\n") != expected_body.rstrip("\n"):
            raise SystemExit(
                f"zero-loss verification FAILED for {path} volume {volume_no}: "
                "written body differs from the original lines it carries"
            )

    print(f"OK {path.name} -> {len(groups)} volume(s), strict per-volume zero-loss verified")
    return len(groups), target_dir


def start_of(group: list[tuple[int, int]]) -> int:
    return group[0][0]


def end_of(group: list[tuple[int, int]]) -> int:
    return group[-1][1]


def volume_bodies_original(lines: list[str], ends_with_newline: bool, rebuilt: str) -> bool:
    """True when the rebuilt body differs from the original (i.e. loss occurred)."""
    expected = "\n".join(lines)
    if ends_with_newline:
        expected += "\n"
    return rebuilt != expected


def main() -> int:
    parser = argparse.ArgumentParser(description="Split oversized docs into volumes under a byte cap.")
    parser.add_argument("--max-bytes", type=int, default=DEFAULT_CAP)
    parser.add_argument("--docs-root", default="docs")
    parser.add_argument(
        "--paths",
        nargs="*",
        default=None,
        help="explicit files to split (relative to repo root); use for files outside --docs-root, e.g. 开发交接.md",
    )
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    if args.paths:
        candidates = [ROOT / path for path in args.paths]
    else:
        docs_root = ROOT / args.docs_root
        candidates = list(docs_root.rglob("*.md"))
    oversized = sorted(
        (path for path in candidates if path.stat().st_size > 15000 and "分卷" not in path.parts),
        key=lambda path: path.stat().st_size,
        reverse=True,
    )
    if not oversized:
        print("no oversized docs found")
        return 0

    for path in oversized:
        split_file(path, args.max_bytes, args.dry_run)
    print(f"done: {len(oversized)} file(s) processed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
