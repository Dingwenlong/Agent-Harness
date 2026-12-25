"""Destructive faults in a disposable Rust-created fixture ONLY. No profile argument."""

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

from candidate import migrate
from constraint_tests import verify_commits, verify_constraints

HISTORY = {"history_" + name for name in ("operations", "policy", "attempts", "turns", "sources")}
STAGES = ("after_create", "during_parent", "after_copy_parent", "during_child",
          "after_copy_child", "after_schema", "after_version", "after_commit")


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def single(db, sql):
    return db.execute(sql).fetchone()[0]


def connect(path=None, mode="ro"):
    addr = ":memory:" if path is None else f"{path.as_uri()}?mode={mode}"
    db = sqlite3.connect(addr, uri=True, isolation_level=None, timeout=0)
    db.executescript("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;"
                     "PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;")
    if path is not None and mode == "ro":
        db.execute("PRAGMA query_only=ON")
    else:
        for version in (8, 9):
            db.create_function(f"ctsk{version}_writer", 0, lambda: 1)
    return db


def manifest(db):
    check(single(db, "PRAGMA application_id") == 0x4354534B, "wrong application")
    check(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "integrity")
    check(not db.execute("PRAGMA foreign_key_check").fetchall(), "foreign keys")
    schema = list(db.execute("SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY type,name"))
    tables = {}
    for kind, name, _, sql in schema:
        if kind != "table":
            continue
        check(re.fullmatch("[A-Za-z0-9_]+", name), "unexpected table")
        fields = "*" if "WITHOUT ROWID" in sql.upper() else "rowid,*"
        rows = sorted(repr(row) for row in db.execute(f'SELECT {fields} FROM "{name}"'))
        tables[name] = (len(rows), sha256(repr(rows).encode()).hexdigest())
    return (single(db, "PRAGMA user_version"), sha256(repr(schema).encode()).hexdigest(), tables)


def idle(db):
    return not single(db, """
        SELECT EXISTS(SELECT 1 FROM tasks WHERE state='running')
            OR EXISTS(SELECT 1 FROM unsettled_roots)
            OR EXISTS(SELECT 1 FROM personal_inference WHERE status='running')
            OR EXISTS(SELECT 1 FROM api_rounds WHERE state='claimed')""")


def baseline(path):
    with closing(connect(path)) as db:
        check(single(db, "PRAGMA journal_mode") == "wal" and idle(db), "busy or not WAL")
        old = manifest(db)
        check(old[0] == 8 and HISTORY.isdisjoint(old[2]), "expected unmodified CTSK 8")
        owner, target = db.execute(
            "SELECT owner_id,target_file FROM model_origin WHERE old_file IS NOT NULL").fetchone()
        volume, index = (int(part, 16) for part in target.split("-"))
        binding = sha256(f"{owner}:{volume}-{index}".encode()).hexdigest()
        check(index == path.stat().st_ino and owner == (path.parent/"owner").read_text()
              and binding == (path.parent/"binding").read_text(), "physical origin mismatch")
        for table in ("task_operations", "approvals", "dispatch_receipts", "feedback_events"):
            check(old[2][table][0] > 0, f"missing {table}")
        check(old[2]["personal_inference"][0] == 4 and old[2]["api_rounds"][0] == 2,
              "missing parent or child receipts")
        for sql in ("SELECT count(*) FROM session_heads WHERE archived=1",
                    "SELECT count(*) FROM dispatch_gates WHERE held=1",
                    "SELECT count(*) FROM personal_inference WHERE status='interrupted'",
                    "SELECT count(*) FROM tasks WHERE outcome='rejected'"):
            check(single(db, sql) > 0, sql)
        return old


def checkpoint(path):
    with closing(connect(path, "rw")) as db:
        check(db.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone() == (0, 0, 0), "busy WAL")


def backup(source, target):
    # SQLite's backup API retains the destination file and its physical binding.
    def progress(status, copied, total):
        check(status in (sqlite3.SQLITE_OK, sqlite3.SQLITE_DONE), "backup not complete")
    with closing(connect(source)) as src, closing(connect(target, "rw")) as dst:
        src.backup(dst, pages=64, progress=progress)
    checkpoint(target)


def snapshot(path):
    with closing(connect(path)) as db:
        return manifest(db)


def migrate_transaction(db, before, expected=None, crash=None):
    def stage(where):
        if where == crash:
            os._exit(70 + STAGES.index(where))
        # These temporary triggers exist only in the dying child. Interrupt
        # the actual INSERT ... SELECT after one row, before SQLite returns.
        if where == "after_create" and crash in ("during_parent", "during_child"):
            table = "next_inference" if crash == "during_parent" else "next_rounds"
            db.create_function("abort_copy", 0, lambda: os._exit(70 + STAGES.index(crash)))
            db.execute(f"""CREATE TEMP TRIGGER interrupt_copy AFTER INSERT ON main.{table}
                        BEGIN SELECT abort_copy(); END""")

    if crash is not None:
        db.execute("PRAGMA cache_size=8")
    db.execute("BEGIN IMMEDIATE")
    check(idle(db) and manifest(db) == before, "drift or active request")
    migrate(db, stage)
    after = manifest(db)
    guards = {row[0] for row in db.execute(
        "SELECT name FROM sqlite_schema WHERE type='trigger' AND name GLOB 'writer9_*'")}
    check(guards == {f"writer9_{table}_{op}" for table, in db.execute(
        "SELECT name FROM pragma_table_list WHERE schema='main' AND type='table' AND name NOT GLOB 'sqlite_*'")
        for op in ("INSERT", "UPDATE", "DELETE")}, "incomplete writer fence")
    check(after[0] == 8 and set(after[2]) == set(before[2]) | HISTORY, "schema scope")
    check(all(after[2][name] == rows for name, rows in before[2].items()), "changed old rows")
    check(all(after[2][name][0] == 0 for name in HISTORY), "backfilled history")
    check(expected is None or expected[1:] == after[1:], "unexpected candidate schema")
    db.execute("PRAGMA user_version=9")
    stage("after_version")
    db.execute("COMMIT")
    stage("after_commit")


def expect_sqlite(code, operation):
    try:
        operation()
    except sqlite3.Error as err:
        check(err.sqlite_errorcode & 255 == code, f"unexpected failure {err}")
        return
    raise RuntimeError(f"missing SQLite refusal {code}")


def preflight(path, saved):
    with closing(connect(path)) as src, closing(connect(saved)) as readonly:
        expect_sqlite(sqlite3.SQLITE_READONLY, lambda: src.backup(readonly))
    with closing(connect(path, "rw")) as db, closing(connect(path, "rw")) as second:
        db.execute("BEGIN IMMEDIATE")
        expect_sqlite(sqlite3.SQLITE_BUSY, lambda: second.execute("BEGIN IMMEDIATE"))
        db.rollback()
        # Refuse actual page allocation without filling the user's drive.
        pages = single(db, "PRAGMA page_count")
        check(single(db, f"PRAGMA max_page_count={pages}") == pages, "no page limit")
        db.execute("BEGIN IMMEDIATE")
        expect_sqlite(sqlite3.SQLITE_FULL, lambda: migrate(db))
        db.rollback()


def request(state):
    print(state, flush=True)
    check(sys.stdin.readline().strip() == "ok", "old writer check failed")


def p21(path, version):
    if os.environ.get("CTSK9_VERIFY_P21") != "1":
        print(f"p21 check skipped at CTSK {version}", file=sys.stderr)
        return
    # Fixed internal.p21 artifact only. No argument may supply an executable.
    package = Path(__file__).resolve().parents[3]/"target"/"desktop-v0.2.0-alpha.6-p21"
    exe = package/"resources"/"agent-daemon.exe"
    check(sha256(exe.read_bytes()).hexdigest() ==
          "7ad59efd86e1e6984930b280a0947fd4b5f10b1c870c799f8274b84bd984b02e", "p21 digest")
    command = dict(op="task_space_v1", owner=(path.parent/"owner").read_text(), create=False)
    probe = subprocess.run([exe, "local-tasks", path], input=json.dumps(command) + "\n",
                           text=True, capture_output=True, check=True, timeout=20)
    reply = json.loads(probe.stdout)
    if version == 9:
        check(reply == {"error": "ERR_SCOPE_INVALID"}, "p21 did not refuse CTSK 9")
    else:
        check(reply["ok"]["capability"] == "task_space_v1", "p21 could not reopen CTSK 8")
    print(f"p21 {'refused' if version == 9 else 'reopened'} CTSK {version}", file=sys.stderr)


def sidecars(app):
    # Only synthetic registration/client state. Never restore it from a task backup.
    return {p.relative_to(app): sha256(p.read_bytes()).digest() for p in app.rglob("*")
            if p.is_file() and not p.name.endswith(("-shm", ".lock"))}


def restore(path, saved, before, expected, *, business_closed):
    # Both the offline cutover and the last verified, write-free image
    # must be known. No override for an unknown or advanced receipt set.
    if business_closed is not True or snapshot(path) != expected or snapshot(saved) != before:
        return False
    checkpoint(path)
    backup(saved, path)
    check(baseline(path) == before, "restore did not preserve all facts")
    return True


def pending_claim(clone):
    check(not idle(clone), "live reservation passed the cutover gate")
    check(single(clone, "SELECT count(*) FROM personal_inference WHERE status='running'") == 1,
          "unknown reservation duplicated")


def run(config):
    profile, app, scratch, crash = config
    temp = Path(gettempdir()).resolve()
    for directory in (profile, app, scratch):
        check(directory.resolve().parent == temp and re.fullmatch(r"r11-[a-f0-9]{32}", directory.name)
              and not directory.is_junction() and not directory.is_symlink(), "requires Rust Temp")
    check(len({profile, app, scratch}) == 3 and (app/".runtime-isolated").is_file(), "invalid roots")
    path = profile/"project-tasks"/"tasks.sqlite3"
    saved = scratch/"verified-v8.sqlite3"
    check(path.resolve() == profile.resolve()/"project-tasks"/"tasks.sqlite3"
          and path.stat().st_nlink == 1, "aliased database")
    identity = path.stat()
    old = baseline(path)
    if crash is not None:
        check(crash in STAGES and snapshot(saved) == old, "unverified crash fixture")
        with closing(connect(path, "rw")) as db:
            migrate_transaction(db, old, reference(saved, old), crash)
        raise RuntimeError("crash not injected")

    state = sidecars(app)
    check(state, "missing isolated registration")
    checkpoint(path)
    saved.touch(exist_ok=False)
    preflight(path, saved)
    check(snapshot(path) == old, "preflight left changes")
    checkpoint(path)
    backup(path, saved)
    check(restore(path, saved, old, old, business_closed=True), "preflight restore")
    request("v8")
    checkpoint(path)
    check(baseline(path) == old, "old reader drift")
    new = reference(saved, old)
    for phase in STAGES:
        if phase == "after_commit":
            request("prepare")
        config = json.dumps([str(profile), str(app), str(scratch), phase])
        child = subprocess.run([sys.executable, "-B", "-X", "utf8", __file__],
                               input=config + "\n", text=True, timeout=45, check=False)
        check(child.returncode == 70 + STAGES.index(phase), f"child failed at {phase}")
        expected = new if phase == "after_commit" else old
        check(snapshot(path) == expected and os.path.samestat(identity, path.stat()), phase)
        print(f"{phase} -> complete CTSK {expected[0]}", file=sys.stderr)
    request("v9")
    p21(path, 9)
    with closing(connect(path)) as src, closing(connect()) as clone:
        src.backup(clone)
        # Python scalar functions cannot set SQLITE_INNOCUOUS. Trust only this
        # verified synthetic memory copy while probing row-level constraints.
        clone.execute("PRAGMA trusted_schema=ON")
        count = verify_constraints(clone)
        check(manifest(clone) == new, "constraint tests leaked rows")
        transactions = verify_commits(clone, pending_claim)
        check(count >= 87 and transactions >= 24, "missing candidate tests")
        # A real post-cutover receipt changes the manifest even when a caller
        # erroneously asserts that business writes stayed disabled.
        advanced = scratch/"advanced.sqlite3"
        advanced.touch(exist_ok=False)
        with closing(connect(advanced, "rw")) as dst:
            clone.backup(dst)
        check(not restore(advanced, saved, old, new, business_closed=True), "overwrote new receipts")
        check(snapshot(advanced) == manifest(clone), "changed advanced copy")
    check(not restore(path, saved, old, new, business_closed=False), "unsafe rollback")
    check(not restore(path, saved, old, new, business_closed=None), "unknown cutover state")
    check(not restore(path, saved, old, old, business_closed=True), "unrecognized state")
    check(snapshot(path) == new and sidecars(app) == state, "post-upgrade drift")
    check(restore(path, saved, old, new, business_closed=True), "rollback refused")
    p21(path, 8)
    request("v8")
    check(baseline(path) == old and sidecars(app) == state and os.path.samestat(identity, path.stat()),
          "rollback changed identity, clients, receipts or rights")
    print(f"SQLite {sqlite3.sqlite_version}, {len(old[2])} -> {len(new[2])} tables, "
          f"{count} constraint refusals, {transactions} transactions; schema SHA-256 {new[1]}",
          file=sys.stderr)


def reference(saved, old):
    with closing(connect(saved)) as src, closing(connect()) as db:
        src.backup(db)
        migrate_transaction(db, old)
        return manifest(db)


if __name__ == "__main__":
    check(len(sys.argv) == 1, "no arguments accepted")
    fields = json.loads(sys.stdin.readline())
    check(len(fields) in (3, 4), "invalid fixture")
    run((*map(Path, fields[:3]), fields[3] if len(fields) == 4 else None))
