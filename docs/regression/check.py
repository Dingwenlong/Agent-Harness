"""Check the cumulative Centaurus matrix. Standard library only, no network."""
import argparse
import html
import json
import re
import sys
from collections import Counter
from pathlib import Path
from urllib.parse import unquote

HERE = Path(__file__).resolve().parent
DOCS = HERE.parent
ROOT = DOCS.parent
STATES = "桌面 部分 离线 原型 设计 暂缓 关闭".split()
LINK = re.compile(r"\[([^\]]*)\]\(([^)]+)\)")
CASE = re.compile(r"[A-Z][A-Z0-9-]*\d{2}")
# Keep independent floors so deleting a case from both tables cannot hide a loss.
# Values are the first published ranges. Additional IDs come from the source tables.
SHEETS = {
    "v0.1-base": ("V0.1", ("archive/v2/architecture-v2.7", "v2/phase-2/acceptance"),
                  "M:5 A:12 I:7 B:7 R:10 W:15 D:15 K:20 P:20 E:33"),
    "v0.1-tasks": ("V0.1", ("v0.1/contracts/acceptance",),
                   "V29-T:25 V29-U:23 V29-F:13 V29-W:8 V29-R:4 V29-M:16 V29-S:12"),
    "interactions": ("V0.1", (), "UI-:49"),
    "v0.2": ("V0.2", ("v0.2/acceptance",),
             "D:11 C1-:9 C2-:7 C3-:5 C4-:3 RUN-:7 SEL-:11 PASTE-:4 DROP-:3 "
             "DIR1-:4 DIR2-:4 DIR3-:4 MT1-:3 MT2-:4 MT3-:4 MT4-:3"),
    "v0.2.1": ("V0.2.1", ("v0.2.1/acceptance",), "TC-:16 BOT-:48 LAUNCH-:10"),
    "v0.2.2": ("V0.2.2", ("v0.2.2/acceptance",), "LANG-:12"),
    "cross-version": ("跨版本", (), "X-:10"),
}
PAGES = {"v0.1": ("interactions", 33), "v0.2.1": ("v0.2.1", 11), "v0.2.2": ("v0.2.2", 4)}


def read(path):
    return path.read_text(encoding="utf-8-sig")


# References to unpublished Alpha sources are inventory entries, never live links.
INVENTORY = "implementation-sources.md"
RECORDS = re.findall(r'<a id="(ref-\d+)"></a>\1 \| `([^`]+)`',
                     read(HERE / INVENTORY))
INDEX = {f"{INVENTORY}#{code}": "../../" + path for code, path in RECORDS}


def baseline(ranges):
    for pair in ranges.split():
        prefix, last = pair.split(":")
        for i in range(1, int(last) + 1):
            yield f"{prefix}{i:02}"


def table(text):
    for number, line in enumerate(text.splitlines(), 1):
        if line.startswith("|"):
            yield number, [v.strip() for v in line.strip().removeprefix("|").removesuffix("|").split("|")]


def compare(errors, scope, expected, actual):
    for label, diff in (("缺失", expected - actual), ("多出", actual - expected)):
        if diff:
            errors.append(f"{scope} {label} " + "、".join(sorted(diff)))


def source_ids(sources, errors):
    ids = []
    for source in sources:
        for _, fields in table(read(DOCS / (source + ".md"))):
            key = fields[0].strip(chr(96))
            if CASE.fullmatch(key):
                ids.append(key)
    for key, count in Counter(ids).items():
        if count > 1:
            errors.append(f"{sources} 重复编号 {key}")
    return set(ids)


def check_links(name, content, errors):
    for number, line in enumerate(content.splitlines(), 1):
        for _, target in LINK.findall(line):
            if name == "README" and target == "index.html":
                continue  # The generated view is compared with the full matrix in main().
            if target.startswith(INVENTORY + "#") and target not in INDEX:
                errors.append(f"{name}:{number} 未登记的开发版依据 {target}")
            rel = unquote(target.partition("#")[0])
            if not rel:
                continue
            path = (HERE / rel).resolve()
            if not path.is_relative_to(ROOT) or not path.exists():
                errors.append(f"{name}:{number} 无效仓库路径 {target}")


def audit():
    errors, cases, keys = [], [], set()
    check_links(INVENTORY, read(HERE / INVENTORY), errors)
    if len(RECORDS) != 39 or len(INDEX) != 39 or len(set(INDEX.values())) != 39:
        errors.append("未公开依据索引缺失或重复")
    for target in INDEX.values():
        if not re.fullmatch(r"\.\./\.\./(?:apps|crates|docs)/[a-zA-Z0-9_./-]+", target) or ".." in target[6:]:
            errors.append("无效的依据路径 " + target)
    used = set()
    version = json.loads(read(ROOT / "apps/desktop/package.json"))["version"]
    lock = json.loads(read(ROOT / "apps/desktop/package-lock.json"))
    if lock["version"] != version or lock["packages"][""]["version"] != version:
        errors.append("桌面包与锁文件版本不同")
    daemon = read(ROOT / "crates/agent-daemon/Cargo.toml")
    if not re.search(r'(?m)^version\s*=\s*"' + re.escape(version) + r'"\s*$', daemon):
        errors.append("桌面包与 agent-daemon 版本不同")
    overview = read(ROOT / "README.md")
    for token in (f"（{version}）", f"target/desktop-v{version}/Centaurus.exe"):
        if token not in overview:
            errors.append("根目录 README.md 缺当前版本或包路径 " + token)
    for name, (version, sources, ranges) in SHEETS.items():
        text = read(HERE / (name + ".md"))
        check_links(name, text, errors)
        used.update(target for _, target in LINK.findall(text) if target in INDEX)
        required = set(baseline(ranges))
        if sources:
            original = source_ids(sources, errors)
            minimum = {key for key in required if not key.startswith("LAUNCH-")}
            compare(errors, name + " 原表", minimum, original & minimum)
            required |= original
        if name == "v0.1-base":
            ledger = read(DOCS / "v0.1/implementation-matrix.md")
            groups = [key for _, row in table(ledger) for key in row[0].split("、")
                      if re.fullmatch(r"[A-Z]\d{2}", key)]
            compare(errors, "V0.1 早期实施台账", required, set(groups))
            if len(groups) != len(set(groups)):
                errors.append("V0.1 早期实施台账有重复编号")
        found = set()
        for number, fields in table(text):
            key = fields[0]
            if key == "场景" or key.startswith("---"):
                continue
            at = f"{name}:{number} {key}"
            if len(fields) != 5 or not all(fields) or not CASE.fullmatch(key):
                errors.append(at + " 应为五个非空字段，首列为场景编号")
                continue
            key, goal, state, evidence, expected = fields
            if (version, key) in keys:
                errors.append(at + " 重复编号")
            keys.add((version, key))
            found.add(key)
            if state not in STATES:
                errors.append(at + " 未知状态 " + state)
            refs = [INDEX.get(link, link) for _, link in LINK.findall(evidence)]
            if not refs:
                errors.append(at + " 缺证据路径")
            if state == "桌面" and not any(r.startswith(("../../apps/", "../../crates/")) for r in refs):
                errors.append(at + " 缺桌面实现或测试")
            if name == "interactions" and not any("/test/" in r for r in refs):
                errors.append(at + " 缺交互回归入口")
            cases.append((version, key, goal, state, evidence, expected, name))
        compare(errors, name, required, found)
    compare(errors, "未公开依据", set(INDEX), used)
    for version, (sheet, minimum) in PAGES.items():
        pages = {f.name for f in (DOCS / "ui" / version / "pages").glob("*.md")}
        if len(pages) < minimum:
            errors.append(f"{version} 分页设计少于 {minimum} 份")
        prefix = f"../ui/{version}/pages/"
        refs = {link.split("#")[0][len(prefix):] for _, link in LINK.findall(read(HERE / (sheet + ".md")))
                if link.startswith(prefix) and link.split("#")[0].endswith(".md")}
        compare(errors, version + " 分页设计", pages, refs)
    index = read(HERE / "README.md")
    for name in ("README", "evolution", "verification"):
        check_links(name, read(HERE / (name + ".md")), errors)
    for name in SHEETS:
        rows = [row for _, row in table(index) if f"]({name}.md)" in row[0]]
        counts = Counter(case[3] for case in cases if case[-1] == name)
        values = [str(counts[s]) for s in STATES] + [str(counts.total())]
        if len(rows) != 1 or rows[0][1:] != values:
            errors.append(name + " 总表状态统计应为 " + " | ".join(values))
    counts = Counter(case[3] for case in cases)
    values = [str(counts[s]) for s in STATES] + [str(counts.total())]
    if [row[1:] for _, row in table(index) if row[0] == "合计"] != [values]:
        errors.append("合计应为 " + " | ".join(values))
    return cases, errors


def cell(value):
    def repository_path(match):
        label, target = match.groups()
        if target in INDEX:
            return f"{label} 〈{INDEX[target][6:]}〉"
        path, _, _ = target.partition("#")
        return f"{label} 〈{(HERE / path).resolve().relative_to(ROOT).as_posix()}〉"

    plain = LINK.sub(repository_path, value)
    return "<td>" + html.escape(plain.replace(chr(96), "")) + "</td>"


def main():
    # Windows pipes can still default to cp950 even in a UTF-8 terminal.
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    cli = argparse.ArgumentParser(description="核对 Centaurus 场景、状态、证据路径和页面设计")
    cli.add_argument("--html", type=Path, help="校验通过后另存一份可搜索的离线 HTML，不覆盖已有文件")
    args = cli.parse_args()
    cases, errors = audit()
    if errors:
        raise SystemExit("\n".join(errors))
    rows = []
    for version, key, goal, state, evidence, expected, _ in cases:
        rows.append("<tr>" + "".join(map(cell, (version, key, goal, state, expected, evidence))) + "</tr>")
    page = read(HERE / "viewer.html.in").replace("<!-- rows -->", "\n".join(rows))
    if args.html:
        if args.html.suffix.lower() != ".html":
            cli.error("仅支持新建 .html 文件")
        with args.html.open("x", encoding="utf-8", newline="\n") as out:
            out.write(page)
        print("已导出离线矩阵。")
    elif not (HERE / "index.html").is_file() or read(HERE / "index.html") != page:
        raise SystemExit("离线矩阵缺失或已过期，请使用 --html 导出到新文件后核对更新。")
    print(f"{len(cases)} 项，{len(SHEETS)} 份明细，原表、状态、页面及公开路径检查通过。{len(INDEX)} 项未公开依据仅核对索引。")


if __name__ == "__main__":
    main()
