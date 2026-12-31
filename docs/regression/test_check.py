"""Regression tests for the inventory and its portable export. No repository writes."""
import re
import unittest
from html.parser import HTMLParser
from unittest.mock import patch

import check


class ExportRows(HTMLParser):
    """Read the actual table, excluding navigation, headings and scripts."""
    def __init__(self):
        super().__init__()
        self.rows = []
        self.in_body = False
        self.in_cell = False

    def handle_starttag(self, tag, attrs):
        if tag == "tbody":
            self.in_body = True
        elif self.in_body and tag == "tr":
            self.rows.append([])
        elif self.in_body and tag == "td":
            self.in_cell = True
            self.rows[-1].append("")

    def handle_data(self, data):
        if self.in_cell:
            self.rows[-1][-1] += data

    def handle_endtag(self, tag):
        if tag == "td":
            self.in_cell = False
        if tag == "tbody":
            self.in_body = False


class MatrixTests(unittest.TestCase):
    matrix = check.HERE / "v0.2.3.md"
    original = check.DOCS / "v0.2.3/acceptance.md"

    def assert_rejected(self, changes, reason):
        read = check.read
        with patch.object(check, "read", lambda p: changes[p] if p in changes else read(p)):
            _, errors = check.audit()
        self.assertIn(reason, "\n".join(errors))

    def test_all_sheets_and_export(self):
        rows, errors = check.audit()
        self.assertEqual(errors, [])
        self.assertEqual(len(check.SHEETS), 8)
        self.assertEqual(len(rows), 585)
        self.assertEqual(len({(r[0], r[1]) for r in rows}), len(rows))
        for v, size in [("V0.2.1", 27), ("V0.2.2", 97), ("V0.2.3", 71)]:
            self.assertEqual(sum(r[0] == v for r in rows), size)
        page = check.render(rows)
        parsed = ExportRows()
        parsed.feed(page)
        self.assertEqual([(r[0], r[1], r[3]) for r in rows],
                         [(v, key, state) for v, key, _, state, _, _ in parsed.rows])
        self.assertNotIn(str(check.ROOT), page)
        self.assertNotIn(check.ROOT.as_posix(), page)

    def test_deleting_entire_group_from_both_tables(self):
        changes = {p: re.sub(r"(?m)^\| INT-.*$", "", check.read(p))
                   for p in (self.original, self.matrix)}
        self.assert_rejected(changes, "原表 缺失 INT-01")

    def test_terminal_mobile_cloud_required_and_matched(self):
        self.assert_groups_required_and_matched(("CLI", "MOB", "CLOUD"))

    def test_host_cloud_members_and_routines_required_and_matched(self):
        self.assert_groups_required_and_matched(("HOST", "CBOT", "CRUN"))

    def test_work_quality_required_and_matched(self):
        self.assert_groups_required_and_matched(("WORK",), count=18, version="v0.2.2")

    def test_edge_quality_required_and_matched(self):
        self.assert_groups_required_and_matched(("EDGE",), count=12)

    def test_quality_gates_stay_in_the_original_batches(self):
        # Swap the milestones everywhere a normal source/matrix equality check looks.
        changes = {}
        for version, key, before, after in (("v0.2.2", "WORK-14", "B5", "B2"),
                                            ("v0.2.3", "EDGE-09", "阶段 5", "阶段 4")):
            for path in (check.DOCS / version / "acceptance.md", check.HERE / (version + ".md")):
                changes[path] = re.sub(rf"(?m)^\| {key} \|.*$",
                                       lambda m: m.group().replace(before, after), check.read(path))
        self.assert_rejected(changes, "WORK-14 应随 B5 验收")
        self.assert_rejected(changes, "EDGE-09 应随 阶段 5 验收")
        plan = check.HERE / "integration.md"
        self.assert_rejected({plan: check.read(plan).replace("EDGE-07–08", "EDGE-09–10")},
                             "实施总纲 阶段 4 应核对 EDGE-07–08")

    def assert_groups_required_and_matched(self, groups, count=6, version="v0.2.3"):
        original = check.DOCS / version / "acceptance.md"
        matrix = check.HERE / (version + ".md")
        prefix = r"(?m)^\| (?:" + "|".join(groups) + r")-\d{2} \|"
        changes = {p: re.sub(prefix + r".*$", "", check.read(p)) for p in (original, matrix)}
        keys = [f"{group}-{n:02}" for group in groups for n in range(1, count + 1)]
        self.assert_rejected(changes, "原表 缺失 " + "、".join(sorted(keys)))
        read = check.read
        for column in (" ", r" [^|]+\| "):
            changed = re.sub(prefix + column, r"\g<0>变更", read(original))
            with patch.object(check, "read", lambda p: changed if p == original else read(p)):
                _, errors = check.audit()
            reasons = "\n".join(errors)
            for key in keys:
                self.assertIn(key + " 与原表场景或通过条件不一致", reasons)

    def test_active_docs_cannot_link_to_removed_paths(self):
        for source in (check.ROOT / "README.md", check.DOCS / "ui/README.md",
                       check.HERE / "real-work.md", check.HERE / "precommit.md",
                       check.DOCS / "v0.2/contracts/storage.md"):
            self.assert_rejected({source: check.read(source) + "\n[stale](missing/retired.md)"},
                                 "无效仓库路径 missing/retired.md")

    def test_real_work_has_its_own_fixed_range(self):
        paths = (check.HERE / "real-work.md", check.DOCS / "v0.2.2/b3.5-tech-review.md")
        both = {p: re.sub(r"(?m)^\| RW-05 .*\n", "", check.read(p)) for p in paths}
        self.assert_rejected(both, "RW-01–12")
        for path in paths:
            content = check.read(path)
            row = next(line for line in content.splitlines() if line.startswith("| RW-10 |"))
            self.assert_rejected({path: content + "\n" + row}, "RW-01–12")
            self.assert_rejected({path: content.replace(row, "| RW-10 | | |")}, "RW-10 字段不完整")

    def test_real_work_gate_stays_between_b3_and_b4(self):
        path = check.HERE / "integration.md"
        original = check.read(path)
        row = next(line for line in original.splitlines() if line.startswith("| 5.5 |"))
        removed = original.replace(row + "\n", "")
        for changed in (removed, removed + "\n" + row, original + "\n" + row,
                        original.replace(row, row.replace("real-work.md", "precommit.md")),
                        original.replace(row, row.replace("RW-01–12", "RW-01–11"))):
            self.assert_rejected({path: changed}, "实施总纲")

    def test_inherited_cases_require_independent_sources(self):
        for name, key in (("base", "M01"), ("engineering", "E01"), ("tasks", "V29-T01")):
            source = check.HERE / "sources" / (name + ".md")
            rows = [fields for _, fields in check.table(check.read(source)) if fields[0] == key]
            self.assertEqual(len(rows), 1)
            incomplete = "| " + key + " | | |"
            changed = re.sub(rf"(?m)^\| {key} .*", incomplete, check.read(source))
            self.assert_rejected({source: changed}, "原表场景不完整 " + key)

    def test_inherited_groups_cannot_lose_or_duplicate_cases(self):
        ledger = check.HERE / "sources/groups.md"
        changed = check.read(ledger).replace("M02、A04", "M02、M02", 1)
        self.assert_rejected({ledger: changed}, "早期实施台账 缺失 A04")
        self.assert_rejected({ledger: changed}, "早期实施台账有重复编号")

    def test_pinned_source_in_portable_export(self):
        source = check.HERE / "sources/base.md"
        url = check.LINK.findall(check.read(source))[0][1]
        self.assertEqual(check.cell(f"[原表]({url})"), f"<td>原表 〈{url}〉</td>")
        changed = re.sub("/blob/[a-f0-9]{40}/", "/blob/main/", check.read(source))
        self.assert_rejected({source: changed}, "原表来源须指向固定提交")

    def test_history_coverage_by_version(self):
        for minor, ids in [(1, range(1, 7)), (2, range(7, 9)), (3, range(9, 11))]:
            name = f"v0.2.{minor}"
            matrix = check.HERE / (name + ".md")
            original = check.DOCS / name / "acceptance.md"
            keys = re.findall(r"(?m)^\| (CTX-\d+) \|", check.read(matrix))
            self.assertEqual(keys, [f"CTX-{i:02}" for i in ids])
            self.assert_rejected({p: re.sub(r"(?m)^\| CTX-.*$", "", check.read(p))
                                  for p in (matrix, original)}, "原表 缺失 " + keys[0])

    def test_co_creation_coverage_and_conditions(self):
        original = check.DOCS / "v0.2.2/acceptance.md"
        matrix = check.HERE / "v0.2.2.md"
        changes = {p: re.sub(r"(?m)^\| BOT-(49|50|51) .*$", "", check.read(p))
                   for p in (original, matrix)}
        self.assert_rejected(changes, "原表 缺失 BOT-49、BOT-50、BOT-51")
        for key in ("BOT-49", "BOT-50", "BOT-51"):
            changed = re.sub(rf"(?m)^(\| {key} \| [^|]+\| )", r"\1变更", check.read(original))
            self.assert_rejected({original: changed}, key + " 与原表场景或通过条件不一致")

    def test_duplicate_source(self):
        source = check.read(self.original)
        row = next(s for s in source.splitlines() if s.startswith("| R5-03 |"))
        self.assert_rejected({self.original: source + "\n" + row}, "重复编号 R5-03")

    def test_runtime_moved_with_its_acceptance_gate(self):
        original = check.DOCS / "v0.2.1/acceptance.md"
        source = check.read(original).replace("| R1-03 | ", "| R1-03 | 变更")
        self.assert_rejected({original: source}, "R1-03 与原表场景或通过条件不一致")

    def test_changed_condition_without_matrix_update(self):
        source = check.read(self.original).replace("| INT-08 | ", "| INT-08 | 变更")
        self.assert_rejected({self.original: source}, "INT-08 与原表场景或通过条件不一致")

    def test_unsupported_state_and_counts(self):
        matrix = check.read(self.matrix).replace("| 设计 |", "| 未知 |", 1)
        self.assert_rejected({self.matrix: matrix}, "未知状态")
        index = check.HERE / "README.md"
        self.assert_rejected({index: check.read(index).replace("| 585 |", "| 555 |")},
                             "合计应为")

    def test_missing_page_and_section(self):
        matrix = check.read(self.matrix).replace("pages/background.md", "pages/missing.md")
        self.assert_rejected({self.matrix: matrix}, "无效仓库路径")
        runtime = check.HERE / "v0.2.1.md"
        matrix = check.read(runtime).replace("#实例与生命周期", "#missing", 1)
        self.assert_rejected({runtime: matrix}, "无效章节")

    def test_missing_export_slot(self):
        template = check.HERE / "viewer.html.in"
        self.assert_rejected({template: check.read(template).replace("<!-- rows -->", "")},
                             "插入点")

    def test_decision_traceability(self):
        baseline = check.HERE / "design-freeze.md"
        self.assert_rejected({baseline: check.read(baseline).replace("INT-08", "INT-88")},
                             "P2-02 未知复验编号 INT-88")


if __name__ == "__main__":
    unittest.main()
