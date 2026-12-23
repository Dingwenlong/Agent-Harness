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
        self.assertEqual(len(rows), 506)
        self.assertEqual(len({(r[0], r[1]) for r in rows}), len(rows))
        for v, size in [("V0.2.1", 21), ("V0.2.2", 74), ("V0.2.3", 21)]:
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
        self.assert_rejected({index: check.read(index).replace("| 506 |", "| 476 |")},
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
