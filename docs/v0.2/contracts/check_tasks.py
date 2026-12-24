"""Executable Phase 1 acceptance examples. Uses a private, disposable SQLite file."""
from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

DDL = (Path(__file__).resolve().parents[3] / "crates/agent-storage/migrations/001-base.sql").read_text(encoding="utf-8")
KEY = ("owner", "finance", "collection")
SOURCE = dict(space_id=KEY[1], resource_ref="manifest", revision=1, policy_revision=1)
SCOPE = dict(owner_id=KEY[0], source_spaces=[KEY[1]], source_refs=[SOURCE],
             privacy_mode="local_only", policy_revision=1)


def encode(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True)


def sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def evidence_digest(key, revision, records):
    fields = [*key, revision]
    seen = set()
    for item in sorted(records, key=lambda row: row["evidence_id"].encode("utf-8")):
        if item["task_id"] != key[2] or item["acceptance_revision"] != revision:
            raise ValueError("stale evidence")
        if item["evidence_id"] in seen:
            raise ValueError("duplicate evidence")
        seen.add(item["evidence_id"])
        if item["kind"] == "review":
            continue
        ref = item["source"]
        fields.extend((item["evidence_id"], item["criterion_id"], ref["space_id"],
                       ref["resource_ref"], ref["revision"], ref["policy_revision"],
                       item["content_sha256"]))
    h = hashlib.sha256()
    for field in fields:
        data = str(field).encode("utf-8")
        h.update(len(data).to_bytes(4, "big"))
        h.update(data)
    return h.hexdigest()


def coverage(manifest, successes, failures):
    expected = set(manifest)
    ok, skipped = set(successes), set(failures)
    if not expected or len(expected) != len(manifest):
        raise ValueError("invalid manifest")
    if ok & skipped or ok | skipped != expected:
        return "unknown"
    if not ok:
        return "fail"
    return "partial" if skipped else "pass"


def aggregate(state, required):
    if not required or set(required) - {"pass", "partial", "fail", "unknown", "waiting_human"}:
        raise ValueError("invalid checks")
    if state == "cancelled":
        return "cancelled"
    if state not in {"completed", "failed"}:
        return "pending"
    if "fail" in required:
        return "rejected"
    if "unknown" in required or state == "failed":
        return "inconclusive"
    if "partial" in required:
        return "partial"
    if "waiting_human" in required:
        return "pending"
    return "accepted"


def memory_quality(origin, day, last_use=0, restored=0):
    if origin == "explicit_default":
        return "active"
    idle = day - max(last_use, restored)
    return "quarantined" if idle >= 180 else "downranked" if idle >= 90 else "active"


def skill_quality(samples, restored_through=0):
    # One version, one authorized projection. Each sample has a full root key.
    by_root = {}
    for root, revision, order, signal in samples:
        if root not in by_root or by_root[root][0] < revision:
            by_root[root] = (revision, order, signal)
    failures = 0
    for _, order, signal in sorted(by_root.values(), key=lambda x: x[1]):
        if order <= restored_through:
            continue
        if failures >= 3:
            return "quarantined"
        if signal == "verified_use":
            failures = 0
        elif signal == "attributed_failure":
            failures += 1
    return "quarantined" if failures >= 3 else "downranked" if failures >= 2 else "active"


class TaskContracts(unittest.TestCase):
    def test_forty_reports(self):
        manifest = list(range(40))
        ok, missing = manifest[:38], manifest[38:]
        result = coverage(manifest, ok + ok, missing)
        self.assertEqual(aggregate("completed", [result, "pass"]), "partial")
        self.assertEqual(coverage(manifest, ok, []), "unknown")
        self.assertEqual(coverage(manifest, manifest, [1]), "unknown")
        self.assertEqual(coverage(manifest, manifest, []), "pass")
        self.assertEqual(coverage(manifest, [], manifest), "fail")
        with self.assertRaises(ValueError):
            coverage([], [], [])

    def test_execution_is_not_acceptance(self):
        for state in ("queued", "running", "waiting_approval", "needs_review", "blocked"):
            self.assertEqual(aggregate(state, ["pass"]), "pending")
        self.assertEqual(aggregate("cancelled", ["pass"]), "cancelled")
        self.assertEqual(aggregate("failed", ["pass"]), "inconclusive")
        self.assertEqual(aggregate("completed", ["waiting_human"]), "pending")
        self.assertEqual(aggregate("completed", ["pass", "fail"]), "rejected")
        self.assertEqual(aggregate("completed", ["pass", "unknown"]), "inconclusive")
        self.assertEqual(aggregate("completed", ["pass", "pass"]), "accepted")
        with self.assertRaises(ValueError):
            aggregate("completed", [])

    def test_evidence_binding(self):
        a = dict(task_id=KEY[2], evidence_id="a", criterion_id="all", acceptance_revision=1,
                 kind="report", source=SOURCE, content_sha256=sha("38 of 40"), scope=SCOPE)
        b = dict(a, evidence_id="b", content_sha256=sha("artifact"))
        digest = evidence_digest(KEY, 1, [a, b])
        self.assertEqual(digest, evidence_digest(KEY, 1, [b, a]))
        self.assertNotEqual(digest, evidence_digest(KEY, 1, [a, dict(b, content_sha256=sha("changed"))]))
        self.assertNotEqual(digest, evidence_digest(KEY, 1, [a, dict(b, source=dict(SOURCE, revision=2))]))
        self.assertEqual(digest, evidence_digest(KEY, 1, [a, b, dict(b, kind="review", evidence_id="c")]))
        for rev, items in [(2, [a]), (1, [a, a])]:
            with self.assertRaises(ValueError):
                evidence_digest(KEY, rev, items)

    def test_relevance_and_restore(self):
        self.assertEqual([memory_quality("inferred_ref", d) for d in (89, 90, 179, 180)],
                         ["active", "downranked", "downranked", "quarantined"])
        self.assertEqual(memory_quality("inferred_ref", 181, restored=180), "active")
        self.assertEqual(memory_quality("explicit_default", 1000), "active")

    def test_independence_and_retraction(self):
        fail = "attributed_failure"
        a = (KEY, 1, 1, fail)
        b = (("owner", "code", "collection"), 1, 2, fail)
        c = (("owner", "finance", "other"), 1, 3, fail)
        self.assertEqual(skill_quality([a, a]), "active")
        self.assertEqual(skill_quality([a, b]), "downranked")
        self.assertEqual(skill_quality([a, b, c]), "quarantined")
        late = (("owner", "finance", "late"), 1, 4, "verified_use")
        self.assertEqual(skill_quality([a, b, c, late]), "quarantined")
        self.assertEqual(skill_quality([a, b, c, late], restored_through=3), "active")
        self.assertEqual(skill_quality([a, b, c, (KEY, 2, 4, "retract"), a]), "downranked")
        self.assertEqual(skill_quality([a, b, (c[0], 1, 3, "input")]), "downranked")
        self.assertEqual(skill_quality([a, b, (c[0], 1, 3, "verified_use")]), "active")

    def test_repeated_correction(self):
        def candidates(records, now):
            groups = {}
            for root, step, cause, day in records:
                if 0 <= now - day < 30:
                    groups.setdefault((step, cause), set()).add(root)
            return {group for group, roots in groups.items() if len(roots) >= 2}
        first = (KEY, "extract", "workflow", 1)
        again = (("owner", "finance", "second"), "extract", "workflow", 20)
        wrong_step = (again[0], "summary", "workflow", 21)
        self.assertEqual(candidates([first, first, wrong_step], 21), set())
        self.assertEqual(candidates([first, again, again], 21), {("extract", "workflow")})
        self.assertEqual(candidates([first, again], 31), set())

    def test_wal_reopen_partial_and_stale_write(self):
        # Demonstrates the storage boundary. No daemon or live account is started.
        with tempfile.TemporaryDirectory(prefix="phase1-task-") as folder:
            path = Path(folder) / "test.db"
            with closing(sqlite3.connect(path, isolation_level=None)) as db:
                db.executescript(DDL)
                self.assertEqual(db.execute("PRAGMA journal_mode").fetchone()[0], "wal")
                db.execute("""INSERT INTO spaces
                    (owner_id,space_id,privacy_mode,manifest_json,operation_id,origin_device_id)
                    VALUES (?,?,'local_only','{}','create','device')""", KEY[:2])
                criterion = dict(criterion_id="all", kind="coverage", required=True, scope=SCOPE,
                                 rule=dict(manifest_ref="manifest", manifest_sha256=sha("40 reports"),
                                           expected_count=40))
                plan = dict(revision=1, scope=SCOPE, criteria=[criterion])
                db.execute("""INSERT INTO tasks
                    (owner_id,space_id,task_id,root_space_id,root_task_id,goal,
                     acceptance_json,privacy_mode,scope_json)
                    VALUES (?,?,?,?,?,'Read all reports',?,'local_only',?)""",
                           (*KEY, *KEY[1:], encode(plan), encode(SCOPE)))
                db.execute("UPDATE tasks SET state='running',revision=revision+1")
                db.execute("UPDATE tasks SET state='completed',revision=revision+1")
                self.assertEqual(db.execute("SELECT outcome FROM tasks").fetchone()[0], "pending")
                evidence = [dict(task_id=KEY[2], evidence_id="ev1", criterion_id="all",
                                 acceptance_revision=1, kind="report", source=SOURCE,
                                 content_sha256=sha("38 of 40"), scope=SCOPE, observed_at_ms=10)]
                checks = [dict(criterion_id="all", verdict="partial", reason="input",
                               evidence_ids=["ev1"])]
                evaluation = dict(task_id=KEY[2], acceptance_revision=1, evaluation_revision=1,
                                  evidence_digest=evidence_digest(KEY, 1, evidence), checks=checks,
                                  outcome="partial", evaluated_at_ms=11, scope=SCOPE)
                statement = """UPDATE tasks SET revision=revision+1, evidence_json=?,
                    evaluation_revision=1, evaluation_json=?, outcome='partial'
                    WHERE owner_id=? AND space_id=? AND task_id=? AND revision=3
                    AND acceptance_revision=1 AND evaluation_revision=0"""
                args = (encode(evidence), encode(evaluation), *KEY)
                db.execute("BEGIN IMMEDIATE")
                self.assertEqual(db.execute(statement, args).rowcount, 1)
                db.rollback()
                self.assertEqual(db.execute("SELECT outcome FROM tasks").fetchone()[0], "pending")
                db.execute("BEGIN IMMEDIATE")
                self.assertEqual(db.execute(statement, args).rowcount, 1)
                db.execute("""INSERT INTO event_outbox
                    (owner_id,space_id,event_id,destination,audience,event_type,payload_json,
                     seq,privacy_mode,scope_json) VALUES (?,?,'event','sse','owner',
                     'task.changed','{}',1,'local_only',?)""", (*KEY[:2], encode(SCOPE)))
                db.commit()
                self.assertEqual(db.execute(statement, args).rowcount, 0)
                with self.assertRaises(sqlite3.IntegrityError):
                    db.execute("UPDATE tasks SET evidence_json='[]'")
                with self.assertRaises(sqlite3.IntegrityError):
                    db.execute("UPDATE tasks SET state='running'")
            with closing(sqlite3.connect(path)) as db:
                db.execute("PRAGMA foreign_keys=ON")
                row = db.execute("SELECT state,outcome,evaluation_revision FROM tasks").fetchone()
                self.assertEqual(row, ("completed", "partial", 1))
                self.assertEqual(db.execute("SELECT head_seq FROM spaces").fetchone()[0], 1)
                self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])
                self.assertEqual(db.execute("PRAGMA integrity_check").fetchone()[0], "ok")


if __name__ == "__main__":
    unittest.main(verbosity=2)
