"""Isolated CTSK 10 -> 11 fault injection. Driven only by the Rust test host."""
from contextlib import closing
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
from tempfile import gettempdir

from migration import (FILES, HERE, V10, fingerprint, idle, install, old, register,
                       require, sandbox, schema, tables)

COPY = "verified-v10.sqlite3"
STAGES = ("begin", *FILES, "fences", "verified", "version", "committed")
READ_STAGES = ("backed_up", "reopened", "before_release")
V11 = (HERE / "schema.sha256").read_text(encoding="ascii").strip()
SEALS = {"legacy_bot_trial", "legacy_bot_binding", "legacy_assignment", "history_legacy",
         "review_baseline", "review_legacy_root"}


def paths(fields):
    profile, app, scratch = map(Path, fields[:3])
    client = fields[3]
    for folder in (profile, app, scratch):
        require(folder.resolve().parent == Path(gettempdir()).resolve() and folder.is_dir()
                and re.fullmatch("r11-[a-f0-9]{32}", folder.name)
                and not folder.is_junction() and not folder.is_symlink(), "private test root required")
    require(len({profile, app, scratch}) == 3 and (app / ".runtime-isolated").is_file()
            and re.fullmatch("[a-f0-9]{64}", client), "no production profiles")
    path = profile / "project-tasks" / "tasks.sqlite3"
    saved = scratch / COPY
    for file, root in ((path, profile), (saved, scratch)):
        require(file.resolve() == root.resolve() / file.relative_to(root)
                and file.stat().st_nlink == 1 and file.is_file(), "unbound or shared file")
    require(not any((profile / f"ctsk{v}.pending").exists() for v in (9, 10)), "previous upgrade")
    return path, app, saved, client


def source(path):
    with closing(old.connect(path)) as db:
        db.execute("BEGIN")
        facts = old.facts(db)
        require(facts[:2] == (10, V10) and idle(db), "not an idle CTSK 10")
        owner, target = db.execute("SELECT owner_id,target_file FROM model_origin WHERE old_file IS NOT NULL").fetchone()
        volume, index = (int(x, 16) for x in target.split("-"))
        binding = sha256(f"{owner}:{volume}-{index}".encode()).hexdigest()
        require(index == path.stat().st_ino and owner == (path.parent / "owner").read_text()
                and binding == (path.parent / "binding").read_text(), "identity changed")
        require(len(facts[2]) == 78 and len(tables(db)) == 66, "incomplete source inventory")
        for name in ("history_operations", "history_sources", "api_rounds", "approvals",
                     "dispatch_receipts", "feedback_events", "task_operations"):
            require(facts[2][name][0] > 0, "missing fixture " + name)
        return facts


def seed(path):
    import assignment_tests
    import learning_tests
    with old.exclusive(path) as db, sandbox() as clone:
        old.copy(db, clone)
        assignment_tests.seed10(clone)
        learning_tests.seed10(clone)
        require(not clone.in_transaction and idle(clone), "seed left live work")
        image = old.facts(clone)
        require(image[:2] == (10, V10) and image[2]["assignment"][0] > 0, "missing legacy bot")
        old.copy(clone, db)
        old.checkpoint(db)
    require(source(path) == image, "seed failed independent reread")
    return image


def compare(before, after):
    require(len(before) == 78 and all(after.get(k) == v for k, v in before.items()),
            "changed or missing old table")
    require({k for k in after.keys() - before.keys() if after[k][0]} == SEALS,
            "unexpected backfill or missing seal")


def migrate(db, before, crash=None):
    def stage(phase):
        if crash == phase:
            os._exit(70 + STAGES.index(phase))

    register(db)
    db.execute("BEGIN IMMEDIATE")
    try:
        require(old.facts(db) == before, "source drifted")
        stage("begin")
        install(db, stage)
        version, digest, data = old.facts(db)
        require((version, digest) == (10, V11), "unexpected publication")
        compare(before[2], data)
        db.execute("PRAGMA user_version=11")
        require(idle(db), "not idle after migration")
        stage("version")
        db.commit()
        stage("committed")
        return 11, digest, data
    finally:
        if db.in_transaction:
            db.rollback()


def preflight(path, before):
    with closing(old.connect(path)) as src, closing(old.connect()) as clone:
        old.copy(src, clone)
        clone.execute("DROP TRIGGER writer10_tasks_DELETE")
        tampered = old.facts(clone)
        try:
            migrate(clone, tampered)
        except ValueError as exc:
            require(str(exc) == "unrecognized CTSK 10" and old.facts(clone) == tampered, "source check")
        else:
            raise AssertionError("accepted missing source trigger")
    with closing(old.connect(path, True)) as db, closing(old.connect(path, True)) as other:
        db.execute("BEGIN IMMEDIATE")
        old.sqlite_refusal(sqlite3.SQLITE_BUSY, lambda: other.execute("BEGIN IMMEDIATE"))
        db.rollback()
        pages = old.one(db, "PRAGMA page_count")
        require(old.one(db, f"PRAGMA max_page_count={pages}") == pages, "page limit")
        old.sqlite_refusal(sqlite3.SQLITE_FULL, lambda: migrate(db, before))
    require(source(path) == before, "failed preflight changed facts")


def restore(path, identity, backup, before, expected, authorized):
    if not authorized() or not os.path.samestat(identity, path.stat()) or old.facts(backup) != before:
        return False
    with old.exclusive(path) as db:
        if old.facts(db) != expected or not idle(db) or not authorized():
            return False
        old.copy(backup, db)
        old.checkpoint(db)
        require(old.facts(db) == before, "in-place restoration failed")
    require(source(path) == before, "source did not reopen")
    return True


def legacy_writer(db, image):
    # A CTSK 10 process knows all previous UDFs. Require a specific failure
    # at prepare time, not an incidental domain constraint on a dummy row.
    with closing(old.connect()) as prev:
        old.copy(db, prev)
        prev.create_function("ctsk9_sha256", 1, old._sha, deterministic=True)
        prev.create_function("ctsk9_slice", 3, old._slice, deterministic=True)
        prev.execute("PRAGMA trusted_schema=ON")
        names = tables(prev)
        require(len(names) == 88, "writer inventory")
        for name in names:
            col = prev.execute(f'PRAGMA table_info("{name}")').fetchone()[1]
            for sql in (f'INSERT INTO "{name}" DEFAULT VALUES',
                        f'UPDATE "{name}" SET "{col}"="{col}" WHERE 0', f'DELETE FROM "{name}" WHERE 0'):
                try:
                    prev.execute("EXPLAIN " + sql)
                except sqlite3.OperationalError as exc:
                    require("no such function: ctsk11_writer" in str(exc), f"unrelated error on {name}")
                else:
                    raise AssertionError("old statement admitted on " + name)
        require(old.facts(prev) == image, "old writer changed data")
        print(f"CTSK 10 missing writer11: {len(names)*3} refused", file=sys.stderr)


def exercise(db, image):
    import assignment_tests
    import credit_tests
    import directory_tests
    import directory_restart_tests
    import graph_tests
    import history_tests
    import learning_tests
    import publish_tests
    legacy_writer(db, image)
    for module, minimum in ((directory_tests, 112), (directory_restart_tests, 47),
                            (assignment_tests, 70), (history_tests, 56),
                            (learning_tests, 53), (credit_tests, 18),
                            (graph_tests, 27), (publish_tests, 2)):
        with sandbox() as clone:
            old.copy(db, clone)
            require(old.facts(clone) == image, "wrong behavior fixture")
            count = module.run(clone)
            require(type(count) is int and count >= minimum, "incomplete " + module.__name__)
            require(not clone.execute("PRAGMA foreign_key_check").fetchall(), "dangling relation")
            require(clone.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "integrity")
            print(f"{module.__name__}: {count} negative cases plus controls", file=sys.stderr, flush=True)


def run(fields):
    path, app, saved, client = paths(fields)
    marker = path.parents[1] / "ctsk11.pending"
    if len(fields) == 7:
        phase, expected, token = fields[4:]
        if phase in READ_STAGES:
            with closing(old.connect(path)) as reader:
                reader.execute("BEGIN")
                require(marker.read_text("ascii") == token and re.fullmatch("[0-9a-f]{64}", token)
                        and fingerprint(old.facts(reader)) == expected, "wrong maintenance snapshot")
                os._exit(90 + READ_STAGES.index(phase))
        before = source(path)
        require(phase in STAGES and fingerprint(before) == expected
                and marker.read_text("ascii") == token and re.fullmatch("[0-9a-f]{64}", token), "invalid child")
        with closing(old.connect(path, True)) as db:
            db.execute("PRAGMA cache_size=8")
            migrate(db, before, phase)
        raise AssertionError("fault point missed")

    require(not marker.exists() and saved.stat().st_size == 0, "unclean window")
    identity = path.stat()
    source(path)
    before = seed(path)
    old.request("v10")
    state = old.sidecars(app, client)
    require(state and source(path) == before, "preflight facts")
    with closing(sqlite3.connect(saved.as_uri()+"?mode=rw", uri=True)) as blank:
        require(old.one(blank, "PRAGMA journal_mode=WAL") == "wal", "backup WAL")
    preflight(path, before)
    with old.exclusive(path) as src, closing(old.connect(saved, True)) as dst:
        require(not schema(dst) and old.facts(src) == before, "backup baseline")
        old.copy(src, dst)
        old.checkpoint(dst)
    require(old.snapshot(saved) == before, "backup did not reopen")
    old.request("fence")
    seal = marker.read_bytes()
    require(len(seal) == 64, "missing marker")

    def authorized():
        return (marker.read_bytes() == seal and old.sidecars(app, client) == state
                and os.path.samestat(identity, path.stat()))

    def stop_reader(phase, expected):
        payload = json.dumps(fields + [phase, fingerprint(expected), seal.decode("ascii")])
        child = subprocess.run([sys.executable, "-B", "-X", "utf8", __file__],
                               input=payload + "\n", text=True, check=False, timeout=90)
        require(child.returncode == 90 + READ_STAGES.index(phase) and authorized()
                and old.snapshot(path) == expected, "lost verification at " + phase)
        print(f"{phase} -> verified {expected[0]}", file=sys.stderr, flush=True)

    with old.exclusive(saved) as backup:
        stop_reader("backed_up", before)
        with closing(sqlite3.connect(saved.as_uri()+"?mode=rw", uri=True, timeout=0)) as other:
            old.sqlite_refusal(sqlite3.SQLITE_BUSY, lambda: other.execute("BEGIN IMMEDIATE"))
        require(restore(path, identity, backup, before, before, authorized), "no verified restore path")
        with closing(old.connect()) as reference:
            old.copy(backup, reference)
            image = migrate(reference, before)
            require(old.facts(reference) == image, "reference drift")
            total = len(tables(reference))
            missing = dict(image[2])
            del missing[next(t for t, in reference.execute(
                "SELECT name FROM pragma_table_list WHERE schema='main' AND type='shadow'"))]
            try:
                compare(before[2], missing)
            except ValueError as exc:
                require(str(exc) == "changed or missing old table", "inventory check")
            else:
                raise AssertionError("missing FTS table was ignored")

        for phase in STAGES:
            require(authorized() and old.facts(backup) == before, "maintenance drift")
            if phase == "committed":
                old.request("prepare")
            payload = json.dumps(fields + [phase, fingerprint(before), seal.decode("ascii")])
            child = subprocess.run([sys.executable, "-B", "-X", "utf8", __file__],
                                   input=payload + "\n", text=True, check=False, timeout=90)
            require(child.returncode == 70 + STAGES.index(phase), f"unreached {phase}")
            expected = image if phase == "committed" else before
            require(authorized() and old.snapshot(path) == expected, f"reopen after {phase}")
            print(f"{phase} -> verified {expected[0]}", file=sys.stderr, flush=True)

        old.request("v11")
        stop_reader("reopened", image)
        with closing(old.connect(path)) as src:
            exercise(src, image)
        require(not restore(path, identity, backup, before, image, lambda: False), "expired lock")
        require(not restore(path, identity, backup, before, before, authorized), "unknown source")
        with closing(old.connect()) as broken:
            old.copy(backup, broken)
            broken.execute("DROP TRIGGER writer10_tasks_UPDATE")
            require(not restore(path, identity, broken, before, image, authorized), "bad backup")
        with closing(old.connect(path)) as observer:
            observer.execute("BEGIN")
            require(old.facts(observer) == image, "drift after checks")
            old.sqlite_refusal(sqlite3.SQLITE_BUSY,
                               lambda: restore(path, identity, backup, before, image, authorized))
        with sandbox() as later, closing(old.connect(path)) as src:
            old.copy(src, later)
            later.execute("UPDATE session_heads SET generation=generation+1 WHERE archived=0")
            changed = saved.parent / "advanced.sqlite3"
            changed.touch(exist_ok=False)
            with closing(sqlite3.connect(changed)) as dst:
                dst.execute("PRAGMA journal_mode=WAL")
                old.copy(later, dst)
            advanced = old.snapshot(changed)
            require(advanced != image and not restore(changed, changed.stat(), backup, before, image,
                                                     lambda: True) and old.snapshot(changed) == advanced,
                    "rollback overwrote newer facts")
        require(authorized() and old.snapshot(path) == image, "changed on refusal")
        require(restore(path, identity, backup, before, image, authorized), "rollback refused")
    require(authorized() and old.snapshot(saved) == before, "final backup check")
    stop_reader("before_release", before)
    old.request("restored")
    old.request("v10")
    require(source(path) == before and not marker.exists() and old.sidecars(app, client) == state,
            "rollback changed original records or authority")
    print(f"Python SQLite {sqlite3.sqlite_version}, 78 -> {len(image[2])} tables, "
          f"writer11={3*total}, source restored; CTSK 11 {V11}", file=sys.stderr)


if __name__ == "__main__":
    require(len(sys.argv) == 1 and __debug__, "test host only")
    fields = json.loads(sys.stdin.readline())
    require(isinstance(fields, list) and len(fields) in (4, 7), "invalid test protocol")
    run(fields)
