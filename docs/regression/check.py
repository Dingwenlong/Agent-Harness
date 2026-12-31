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
    "inherited-base": ("V0.1", ("regression/sources/base", "regression/sources/engineering"),
                       "M:5 A:12 I:7 B:7 R:10 W:15 D:15 K:20 P:20 E:33"),
    "inherited-tasks": ("V0.1", ("regression/sources/tasks",),
                        "V29-T:25 V29-U:23 V29-F:13 V29-W:8 V29-R:4 V29-M:16 V29-S:12"),
    "interactions": ("V0.1", (), "UI-:49"),
    "v0.2": ("V0.2", ("v0.2/acceptance",),
             "D:11 C1-:9 C2-:7 C3-:5 C4-:3 RUN-:7 SEL-:11 PASTE-:4 DROP-:3 "
             "DIR1-:4 DIR2-:4 DIR3-:4 MT1-:3 MT2-:4 MT3-:4 MT4-:3"),
    "v0.2.1": ("V0.2.1", ("v0.2.1/acceptance",), "R1-:4 R2-:5 LANG-:12 CTX-:6"),
    "v0.2.2": ("V0.2.2", ("v0.2.2/acceptance",), "TC-:16 BOT-:51 LAUNCH-:10 CTX-:7-8 WORK-:18"),
    "v0.2.3": ("V0.2.3", ("v0.2.3/acceptance",),
               "CLI-:6 MOB-:6 HOST-:6 CLOUD-:6 CBOT-:6 CRUN-:6 R3-:4 R4-:4 R5-:5 INT-:8 CTX-:9-10 EDGE-:12"),
    "cross-version": ("跨版本", (), "X-:10"),
}
PAGES = {"v0.2": ("interactions", 33), "v0.2.1": ("v0.2.1", 4),
         "v0.2.2": ("v0.2.2", 12), "v0.2.3": ("v0.2.3", 11)}


def read(path):
    return path.read_text(encoding="utf-8-sig")


def baseline(ranges):
    for pair in ranges.split():
        prefix, span = pair.split(":")
        first, _, last = span.rpartition("-")
        for i in range(int(first or 1), int(last) + 1):
            yield f"{prefix}{i:02}"


def table(text):
    for number, line in enumerate(text.splitlines(), 1):
        if line.startswith("|"):
            yield number, [v.strip() for v in line.strip().removeprefix("|").removesuffix("|").split("|")]


def compare(errors, scope, expected, actual):
    for label, diff in (("缺失", expected - actual), ("多出", actual - expected)):
        if diff:
            errors.append(f"{scope} {label} " + "、".join(sorted(diff)))


def source_rows(sources, errors):
    rows = {}
    for source in sources:
        path = DOCS / (source + ".md")
        for number, fields in table(read(path)):
            key = fields[0].strip(chr(96))
            if CASE.fullmatch(key):
                if path.parent == HERE / "sources":
                    width = 5 if path.stem == "engineering" else 3
                    if len(fields) != width or not all(fields):
                        errors.append(f"{source}:{number} 原表场景不完整 {key}")
                if key in rows:
                    errors.append(f"{source}:{number} 重复编号 {key}")
                rows[key] = fields[1:]
    return rows


def heading_ids(path):
    headings = re.findall(r"^#{1,6} (.+)$", read(path), re.MULTILINE)
    return {re.sub(r"[^\w\-\u3000]", "", h.strip().lower().replace(" ", "-")) for h in headings}


def check_links(name, content, errors, base=HERE):
    for number, line in enumerate(content.splitlines(), 1):
        for _, target in LINK.findall(line):
            if target.startswith(("https://", "http://")):
                continue
            rel, _, fragment = unquote(target).partition("#")
            path = (base / rel).resolve() if rel else (base / (name + ".md")).resolve()
            if not path.is_relative_to(ROOT) or not path.exists():
                errors.append(f"{name}:{number} 无效仓库路径 {target}")
            elif fragment and path.suffix == ".md" and fragment not in heading_ids(path):
                errors.append(f"{name}:{number} 无效章节 {target}")


def check_decisions(keys, errors):
    # These are references to existing scenarios, not nine more cases.
    expected = set(baseline("P0-:1 P1-:6 P2-:2"))
    seen = set()
    for number, fields in table(read(HERE / "design-freeze.md")):
        issue = fields[0]
        if not re.fullmatch(r"P[012]-\d+", issue):
            continue
        if issue in seen or len(fields) != 3 or not LINK.search(fields[1]):
            errors.append(f"design-freeze:{number} 重复或不完整的修订 {issue}")
            continue
        seen.add(issue)
        if issue == "P1-06":
            if fields[2] != f"全部 {len(keys)} 项":
                errors.append("P1-06 检查数量与矩阵不符")
            continue
        for key in fields[2].split("、"):
            if not any((v, key) in keys for v in ("V0.2.1", "V0.2.2", "V0.2.3")):
                errors.append(f"{issue} 未知复验编号 {key}")
    compare(errors, "设计修订", expected, seen)


def check_real_work(errors):
    """Product scenarios are independently numbered, outside the exported technical sheets."""
    wanted = list(baseline("RW-:12"))
    for path, width in ((HERE / "real-work.md", 5), (DOCS / "v0.2.2/b3.5-tech-review.md", 3)):
        seen = []
        for number, fields in table(read(path)):
            key = fields[0].strip(chr(96))
            if not key.startswith("RW-"):
                continue
            seen.append(key)
            if len(fields) != width or not all(fields):
                errors.append(f"{path.name}:{number} {key} 字段不完整")
        if seen != wanted:
            errors.append(f"{path.name} 应逐项按序列出 RW-01–12，实际为 " + "、".join(seen))


def check_quality_batches(cases, errors):
    """Catch coordinated edits to both the source and the matrix that move a gate."""
    gates = {key: (goal, expected) for _, key, goal, _, _, expected, _ in cases
             if key.startswith(("WORK-", "EDGE-"))}
    sequence = [str(n) for n in range(3, 15)]
    sequence.insert(3, "5.5")
    plan = [row for _, row in table(read(HERE / "integration.md"))
            if row[0] == "5.5" or (row[0].isdecimal() and 3 <= int(row[0]) <= 14)]
    if [row[0] for row in plan] != sequence:
        errors.append("实施总纲缺少批次或顺序变化")
        return
    product = plan.pop(3)
    refs = LINK.findall(product[3]) if len(product) == 4 else []
    if (len(product) != 4 or not all(product) or not product[1].startswith("V0.2.2 · B3.5 ")
            or ("RW-01–12", "real-work.md") not in refs
            or not any(url == "../v0.2.2/acceptance.md#b35-真实工作闭环验证" for _, url in refs)
            or re.search(r"(WORK|EDGE)-\d", product[3])):
        errors.append("实施总纲 5.5 须单列 B3.5、RW-01–12 和试用签核")
    for group, start, sizes in (("WORK", 0, (2, 3, 5, 2, 4, 2)), ("EDGE", 6, (2,) * 6)):
        first = 1
        for batch, size in enumerate(sizes, 1):
            last = first + size - 1
            label = f"B{batch}" if group == "WORK" else f"阶段 {batch}"
            span = f"{group}-{first:02}–{last:02}"
            row = plan[start + batch - 1]
            assigned = [item for item in row[-1].split("、") if item.startswith(("WORK-", "EDGE-"))]
            if len(row) != 4 or assigned != [span]:
                errors.append(f"实施总纲 {label} 应核对 {span}")
            for number in range(first, last + 1):
                key = f"{group}-{number:02}"
                if key in gates and not all(field.startswith(label + " ") for field in gates[key]):
                    errors.append(f"{key} 应随 {label} 验收")
            first = last + 1


def audit():
    errors, cases, keys = [], [], set()
    version = json.loads(read(ROOT / "apps/desktop/package.json"))["version"]
    lock = json.loads(read(ROOT / "apps/desktop/package-lock.json"))
    if lock["version"] != version or lock["packages"][""]["version"] != version:
        errors.append("桌面包与锁文件版本不同")
    daemon = read(ROOT / "core/agent-daemon/Cargo.toml")
    if not re.search(r'(?m)^version\s*=\s*"' + re.escape(version) + r'"\s*$', daemon):
        errors.append("桌面包与 agent-daemon 版本不同")
    overview = read(ROOT / "README.md")
    for token in (f"V{version}", f"target/desktop-v{version}/Centaurus.exe"):
        if token not in overview:
            errors.append("根目录 README.md 缺当前版本或包路径 " + token)
    for name, (version, sources, ranges) in SHEETS.items():
        text = read(HERE / (name + ".md"))
        check_links(name, text, errors)
        required = set(baseline(ranges))
        if sources:
            original = source_rows(sources, errors)
            minimum = {key for key in required if not key.startswith("LAUNCH-")}
            compare(errors, name + " 原表", minimum, original.keys() & minimum)
            required.update(original)
        if name == "inherited-base":
            ledger = read(HERE / "sources/groups.md")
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
            refs = [link for _, link in LINK.findall(evidence)]
            if not refs:
                errors.append(at + " 缺证据路径")
            if state == "桌面" and not any(r.startswith(("../../apps/", "../../core/")) for r in refs):
                errors.append(at + " 缺桌面实现或测试")
            if name == "interactions" and not any("/test/" in r for r in refs):
                errors.append(at + " 缺交互回归入口")
            if (name == "v0.2.3" or key.startswith(("CTX-", "WORK-")) or key in ("BOT-49", "BOT-50", "BOT-51")
                    or (name == "v0.2.1" and key.startswith(("R", "INT-")))):
                fields = original.get(key, [])
                if len(fields) != 2 or not all(fields) or expected != "。".join(fields) + "。":
                    errors.append(at + " 与原表场景或通过条件不一致")
                if not any(r.partition("#")[0] == f"../{name}/acceptance.md" for r in refs):
                    errors.append(at + " 缺原验收表引用")
            cases.append((version, key, goal, state, evidence, expected, name))
        compare(errors, name, required, found)
    for version, (sheet, minimum) in PAGES.items():
        pages = {f.name for f in (DOCS / "ui" / version / "pages").glob("*.md")}
        if len(pages) < minimum:
            errors.append(f"{version} 分页设计少于 {minimum} 份")
        prefix = f"../ui/{version}/pages/"
        refs = {link.split("#")[0][len(prefix):] for _, link in LINK.findall(read(HERE / (sheet + ".md")))
                if link.startswith(prefix) and link.split("#")[0].endswith(".md")}
        compare(errors, version + " 分页设计", pages, refs)
    check_links("README", overview, errors, ROOT)
    check_links("README", read(DOCS / "ui/README.md"), errors, DOCS / "ui")
    for release in ("v0.2", "v0.2.1", "v0.2.2", "v0.2.3"):
        for folder in (DOCS / release, DOCS / "ui" / release):
            for path in folder.rglob("*.md"):
                check_links(path.stem, read(path), errors, path.parent)
    for path in (HERE / "sources").glob("*.md"):
        content = read(path)
        check_links(path.stem, content, errors, path.parent)
        origins = [url for _, url in LINK.findall(content) if url.startswith(("https://", "http://"))]
        if not origins or not all(re.fullmatch(
                r"https://github\.com/Dingwenlong/Agent-Harness/blob/[a-f0-9]{40}/docs/.+", url)
                for url in origins):
            errors.append(f"sources/{path.name} 原表来源须指向固定提交")
    index = read(HERE / "README.md")
    check_decisions(keys, errors)
    check_quality_batches(cases, errors)
    check_real_work(errors)
    for name in ("README", "evolution", "verification", "integration", "design-freeze", "real-work", "precommit"):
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
    if read(HERE / "viewer.html.in").count("<!-- rows -->") != 1:
        errors.append("离线矩阵模板必须有且仅有一个条目插入点")
    return cases, errors


def cell(value):
    def repository_path(match):
        label, target = match.groups()
        if target.startswith(("https://", "http://")):
            return f"{label} 〈{target}〉"
        path, marker, section = target.partition("#")
        relative = (HERE / path).resolve().relative_to(ROOT).as_posix()
        return f"{label} 〈{relative}{marker}{section}〉"

    plain = LINK.sub(repository_path, value)
    return "<td>" + html.escape(plain.replace(chr(96), "")) + "</td>"


def render(cases):
    # No user data or local absolute paths go into the portable view.
    rows = []
    for version, key, goal, state, evidence, expected, _ in cases:
        rows.append("<tr>" + "".join(map(cell, (version, key, goal, state, expected, evidence))) + "</tr>")
    return read(HERE / "viewer.html.in").replace("<!-- rows -->", "\n".join(rows))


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
    print(f"{len(cases)} 项，{len(SHEETS)} 份明细，原表、状态、页面及证据路径检查通过。")
    if args.html:
        if args.html.suffix.lower() != ".html":
            cli.error("仅支持新建 .html 文件")
        page = render(cases)
        with args.html.open("x", encoding="utf-8") as out:
            out.write(page)
        print("已导出离线矩阵。")


if __name__ == "__main__":
    main()
