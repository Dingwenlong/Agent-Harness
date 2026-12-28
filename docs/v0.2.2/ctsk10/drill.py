"""Isolated, non-shipping CTSK 9 -> 10 review. The native test holds the root lock."""
from contextlib import closing, contextmanager
from hashlib import sha256
from pathlib import Path
from tempfile import gettempdir
import json
import os
import re
import sqlite3
import subprocess
import sys

from candidate import HERE, V9, fingerprint, install, require, schema, tables

# Reuse the reviewed UTF-16 and SHA-256 test implementations, on memory copies only.
sys.path.insert(0, str(HERE.parents[1] / "v0.2.1" / "ctsk9"))
from constraint_tests import _seed, _sha, _slice

V10 = (HERE / "schema.sha256").read_text(encoding="ascii").strip()
STAGES = ("created", "during_parent", "dispatch_gates", "during_child", "dispatch_receipts",
          "upgrade.sql", "identity.sql", "assignment.sql", "verified", "version", "committed")
COPY = "verified-v9.sqlite3"


def one(db, sql):
    return db.execute(sql).fetchone()[0]


def connect(path=None, write=False):
    name = ":memory:" if path is None else path.as_uri() + ("?mode=rw" if write else "?mode=ro")
    db = sqlite3.connect(name, uri=True, isolation_level=None, timeout=0)
    db.executescript("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; "
                     "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA temp_store=MEMORY;")
    if path is not None:
        require(one(db, "PRAGMA journal_mode") == "wal", "expected WAL")
    if path is None or write:
        for version in (8, 9, 10):
            db.create_function(f"ctsk{version}_writer", 0, lambda: 1)
    else:
        db.execute("PRAGMA query_only=ON")
    return db


def facts(db):
    require(one(db, "PRAGMA application_id") == 0x4354534B, "wrong application")
    require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "integrity")
    require(not db.execute("PRAGMA foreign_key_check").fetchall(), "foreign key")
    rows = schema(db)
    contents = {}
    for kind, table, _, sql in rows:
        if kind == "table":
            require(re.fullmatch(r"[a-zA-Z0-9_]+", table), "unexpected identifier")
            fields = "*" if "WITHOUT ROWID" in sql.upper() else "rowid,*"
            # Python repr distinguishes bytes, text, integer, float and NULL.
            data = sorted(repr(row) for row in db.execute(f'SELECT {fields} FROM "{table}"'))
            contents[table] = (len(data), fingerprint(data))
    return one(db, "PRAGMA user_version"), fingerprint(rows), contents


def snapshot(path):
    with closing(connect(path)) as db:
        db.execute("BEGIN")
        return facts(db)


def idle(db):
    # A parked, unconsumed approval may survive only behind a held root gate.
    busy = one(db, """SELECT EXISTS(SELECT 1 FROM tasks WHERE state='running')
        OR EXISTS(SELECT 1 FROM unsettled_roots)
        OR EXISTS(SELECT 1 FROM personal_inference WHERE status='running')
        OR EXISTS(SELECT 1 FROM api_rounds WHERE state='claimed')
        OR EXISTS(SELECT 1 FROM approvals a WHERE a.state IN ('pending','approved') AND NOT EXISTS(
         SELECT 1 FROM tool_journal j JOIN dispatch_gates g USING(owner_id,space_id,task_id)
          WHERE j.owner_id=a.owner_id AND j.space_id=a.space_id AND j.execution_id=a.execution_id
          AND j.state='pending_approval' AND g.held=1))""")
    if one(db, "PRAGMA user_version") == 10:
        busy |= one(db, """SELECT EXISTS(SELECT 1 FROM bot_trial_call WHERE status='running')
                        OR EXISTS(SELECT 1 FROM bot_binding WHERE status IN ('pending','applied_unverified'))""")
    return not busy


def baseline(path):
    with closing(connect(path)) as db:
        db.execute("BEGIN")
        old = facts(db)
        require(old[:2] == (9, V9) and idle(db), "not an idle reviewed CTSK 9")
        owner, target = db.execute("""SELECT owner_id,target_file FROM model_origin
                                  WHERE old_file IS NOT NULL""").fetchone()
        volume, index = (int(x, 16) for x in target.split("-"))
        binding = sha256(f"{owner}:{volume}-{index}".encode()).hexdigest()
        require(index == path.stat().st_ino and owner == (path.parent/"owner").read_text()
                and binding == (path.parent/"binding").read_text(), "unbound import")
        for table in ("task_operations", "approvals", "dispatch_receipts", "feedback_events",
                      "history_policy", "history_sources", "history_turns", "api_rounds"):
            require(old[2][table][0] > 0, f"missing sample {table}")
        for sql in ("SELECT count(*) FROM session_heads WHERE archived=1",
                    "SELECT count(*) FROM dispatch_gates WHERE held=1",
                    "SELECT count(*) FROM personal_inference WHERE status='interrupted'",
                    "SELECT count(*) FROM tasks WHERE outcome='rejected'"):
            require(one(db, sql) > 0, "incomplete fixture")
        return old


def checkpoint(db):
    require(db.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone() == (0, 0, 0), "WAL busy")


def copy(src, dst):
    def progress(status, remaining, total):
        require(status in (sqlite3.SQLITE_OK, sqlite3.SQLITE_DONE), "database backup blocked")
    src.backup(dst, pages=64, progress=progress)


def migrate(db, old, crash=None):
    def stage(name):
        if crash == name:
            os._exit(70 + STAGES.index(name))
        if name == "created" and crash in ("during_parent", "during_child"):
            target = "next_dispatch_gates" if crash == "during_parent" else "next_dispatch_receipts"
            db.create_function("interrupt_copy", 0, lambda: os._exit(70 + STAGES.index(crash)))
            db.execute(f"""CREATE TEMP TRIGGER interrupt AFTER INSERT ON main.{target}
                            BEGIN SELECT interrupt_copy(); END""")

    db.execute("BEGIN IMMEDIATE")
    try:
        require(facts(db) == old and idle(db), "baseline drift or live claim")
        install(db, stage)
        version, digest, data = facts(db)
        require((version, digest) == (9, V10), "early publication or unexpected schema")
        require(all(data.get(k) == v for k, v in old[2].items()), "changed old facts")
        require(all(data[k][0] == 0 for k in data.keys() - old[2].keys()), "backfill")
        db.execute("PRAGMA user_version=10")
        stage("version")
        db.commit()
        stage("committed")
        return (10, digest, data)
    finally:
        if db.in_transaction:
            db.rollback()


def sqlite_refusal(code, operation):
    try:
        operation()
    except sqlite3.Error as exc:
        require(exc.sqlite_errorcode & 255 == code, f"unexpected SQLite error {exc}")
    else:
        raise AssertionError(f"missing SQLite error {code}")


def preflight(path, saved, before):
    with closing(connect(path)) as src, closing(connect()) as wrong:
        copy(src, wrong)
        wrong.execute("DROP TRIGGER writer9_tasks_DELETE")
        changed = facts(wrong)
        try:
            migrate(wrong, changed)
        except ValueError as exc:
            require(str(exc) == "not the reviewed CTSK 9 schema", "unexpected schema refusal")
        else:
            raise AssertionError("modified schema was accepted")
        require(facts(wrong) == changed, "modified clone mutated on refusal")
    with closing(connect(path)) as src, closing(connect(saved)) as readonly:
        sqlite_refusal(sqlite3.SQLITE_READONLY, lambda: src.backup(readonly))
    with closing(connect(path, True)) as db, closing(connect(path, True)) as second:
        db.execute("BEGIN IMMEDIATE")
        sqlite_refusal(sqlite3.SQLITE_BUSY, lambda: second.execute("BEGIN IMMEDIATE"))
        db.rollback()
        pages = one(db, "PRAGMA page_count")
        require(one(db, f"PRAGMA max_page_count={pages}") == pages, "page limit")
        sqlite_refusal(sqlite3.SQLITE_FULL, lambda: migrate(db, before))
    require(snapshot(path) == before, "failed preflight changed baseline")


def sidecars(app, client):
    for folder in ("pending-v1", "pending-context-v1", "pending-bot-v1"):
        home = app / folder / client
        require(not home.is_symlink() and not home.is_junction(), "unsafe client")
        if home.exists():
            require(home.is_dir(), "invalid journal")
            for scope in home.iterdir():
                require(re.fullmatch("[a-f0-9]{64}", scope.name) and scope.is_dir()
                        and not scope.is_junction() and not scope.is_symlink(), "invalid scope")
                require(not any(scope.iterdir()), "unresolved operation")
    return {p.relative_to(app): sha256(p.read_bytes()).digest() for p in app.rglob("*")
            if p.is_file() and not p.name.endswith(("-shm", ".lock"))}


def request(stage):
    print(stage, flush=True)
    require(sys.stdin.readline().strip() == "ok", "native guard failure")


@contextmanager
def exclusive(path):
    with closing(connect(path, True)) as db:
        db.execute("PRAGMA locking_mode=EXCLUSIVE")
        db.execute("BEGIN EXCLUSIVE")
        db.commit()
        checkpoint(db)
        yield db


def restore(path, identity, backup, before, expected, authorities):
    # Never reconstitute rollback permission from an on-disk marker. The
    # sole caller owns the original open window and both file handles.
    if not authorities() or not os.path.samestat(identity, path.stat()) or facts(backup) != before:
        return False
    with exclusive(path) as db:
        if facts(db) != expected or not idle(db) or not authorities():
            return False
        copy(backup, db)
        checkpoint(db)
        require(facts(db) == before, "restore mismatch")
    require(baseline(path) == before, "failed independent reopen")
    return True


def exercise(new_db, new, saved, before, scratch):
    import identity_tests as roles
    import assignment_tests as work

    with closing(connect()) as clone:
        copy(new_db, clone)
        # SQLite's Python binding cannot mark functions INNOCUOUS. Only a
        # verified private in-memory clone may run the behavioral probes.
        require(facts(clone) == new, "unverified test clone")
        clone.create_function("ctsk9_sha256", 1, _sha, deterministic=True)
        clone.create_function("ctsk9_slice", 3, _slice, deterministic=True)
        clone.execute("PRAGMA trusted_schema=ON")
        require(idle(clone), "non-idle candidate")
        with roles._undo(clone, "unpark"):
            clone.execute("UPDATE dispatch_gates SET held=0,gate_revision=gate_revision+1 WHERE held=1")
            require(not idle(clone), "live approval was ignored")
        with roles._undo(clone, "trial_claim"):
            owner, space = one(clone, "SELECT owner_id FROM personal_home"), roles._id(clone)
            _seed(clone, (owner, space), sessions=(roles._id(clone),))
            bot, draft = roles._id(clone), roles._id(clone)
            roles._create(clone, owner, bot)
            roles._draft(clone, owner, bot, draft)
            trial = roles._trial(clone, owner, space, bot, draft, channel="model")
            roles._reserve(clone, owner, space, trial, roles._id(clone))
            require(not idle(clone), "trial reservation passed the maintenance gate")
        identities = roles.verify(clone)
        assignments = work.verify(clone)
        require(identities >= 66 and assignments >= 65, "incomplete constraint suite")
        require(facts(clone) == new, "constraint probes leaked data")
        owner, space = clone.execute("SELECT owner_id,space_id FROM personal_home").fetchone()
        clone.execute("BEGIN IMMEDIATE")
        roles.seed(clone, owner, space)
        clone.commit()
        advanced = scratch / "post-release.sqlite3"
        advanced.touch(exist_ok=False)
        with closing(sqlite3.connect(advanced)) as dst:
            copy(clone, dst)
        written = snapshot(advanced)
        require(written != new and not restore(advanced, advanced.stat(), saved, before, new,
                                               lambda: True), "overwrote a newer operation")
        require(snapshot(advanced) == written, "changed advanced ledger")
        print(f"constraint refusals: identity={identities}, assignment={assignments}", file=sys.stderr)


def paths(fields):
    require(len(fields) == 4, "invalid fixture")
    profile, app, scratch = map(Path, fields[:3])
    client = fields[3]
    for path in (profile, app, scratch):
        require(path.resolve().parent == Path(gettempdir()).resolve()
                and re.fullmatch("r11-[a-f0-9]{32}", path.name)
                and not path.is_junction() and not path.is_symlink(), "Rust Temp only")
    require(len({profile, app, scratch}) == 3 and (app/".runtime-isolated").is_file()
            and re.fullmatch("[a-f0-9]{64}", client), "not isolated")
    path = profile / "project-tasks" / "tasks.sqlite3"
    saved = scratch / COPY
    for p, base in ((path, profile), (saved, scratch)):
        require(p.resolve() == base.resolve()/p.relative_to(base) and p.stat().st_nlink == 1,
                "physical identity mismatch")
    require(not (profile/"ctsk9.pending").exists(), "incomplete previous upgrade")
    return path, app, scratch, client


def run(fields):
    crash = fields[4] if len(fields) == 7 else None
    path, app, scratch, client = paths(fields[:4])
    saved = scratch / COPY
    marker = path.parents[1] / "ctsk10.pending"
    original = path.stat()
    old = baseline(path)
    if crash:
        require(crash in STAGES and marker.is_file() and len(marker.read_bytes()) == 64
                and fingerprint(old) == fields[5] and marker.read_text("ascii") == fields[6], "invalid crash stage")
        with closing(connect(path, True)) as db:
            db.execute("PRAGMA cache_size=8")
            migrate(db, old, crash)
        raise AssertionError("missing crash injection")

    require(not marker.exists() and saved.stat().st_size == 0, "unclean rehearsal")
    request("v9")
    state = sidecars(app, client)
    require(state and baseline(path) == old, "old reader drift")
    with closing(sqlite3.connect(saved.as_uri()+"?mode=rw", uri=True)) as blank:
        require(one(blank, "PRAGMA journal_mode=WAL") == "wal", "backup WAL")
    preflight(path, saved, old)
    with exclusive(path) as source, closing(connect(saved, True)) as dst:
        require(not schema(dst) and facts(source) == old, "backup baseline")
        copy(source, dst)
        checkpoint(dst)
    require(snapshot(saved) == old, "backup did not reopen")
    request("fence")
    seal = marker.read_bytes()
    require(len(seal) == 64, "no maintenance seal")

    def authorized():
        return (marker.read_bytes() == seal and sidecars(app, client) == state
                and os.path.samestat(original, path.stat()))

    with exclusive(saved) as backup:
        with closing(sqlite3.connect(saved.as_uri()+"?mode=rw", uri=True, timeout=0)) as other:
            sqlite_refusal(sqlite3.SQLITE_BUSY, lambda: other.execute("BEGIN IMMEDIATE"))
        require(restore(path, original, backup, old, old, authorized), "unverified restore path")
        with closing(connect()) as reference:
            copy(backup, reference)
            new = migrate(reference, old)
            require(new == facts(reference), "reference not committed")
            guards = 3 * len(tables(reference))

        for phase in STAGES:
            require(authorized() and facts(backup) == old, "maintenance precondition")
            if phase == "committed":
                request("prepare")
            config = json.dumps(fields + [phase, fingerprint(old), seal.decode("ascii")])
            child = subprocess.run([sys.executable, "-B", "-X", "utf8", __file__],
                                   input=config + "\n", text=True, check=False, timeout=60)
            require(child.returncode == 70 + STAGES.index(phase), f"did not reach {phase}")
            expected = new if phase == "committed" else old
            require(authorized() and snapshot(path) == expected, f"reopen after {phase}")
            print(f"{phase} -> verified CTSK {expected[0]}", file=sys.stderr)

        request("v10")
        with closing(connect(path)) as source:
            exercise(source, new, backup, old, scratch)
        require(not restore(path, original, backup, old, new, lambda: False), "closed window")
        require(not restore(path, original, backup, old, old, authorized), "unrecognized state")
        with closing(connect()) as tampered:
            copy(backup, tampered)
            tampered.execute("DROP TRIGGER writer9_tasks_UPDATE")
            require(not restore(path, original, tampered, old, new, authorized), "changed backup")
        with closing(connect(path)) as observer:
            observer.execute("BEGIN")
            require(facts(observer) == new, "observer saw invalid snapshot")
            sqlite_refusal(sqlite3.SQLITE_BUSY,
                           lambda: restore(path, original, backup, old, new, authorized))
        require(snapshot(path) == new and authorized(), "drift after refusal")
        require(restore(path, original, backup, old, new, authorized), "rollback refused")
    require(authorized() and snapshot(saved) == old, "final pin check")
    request("restored")
    request("v9")
    require(baseline(path) == old and not marker.exists() and sidecars(app, client) == state,
            "rollback changed identity, registration or original facts")
    print(f"SQLite {sqlite3.sqlite_version}, {len(old[2])} -> {len(new[2])} tables; "
          f"writer10 guards={guards}; restored 9; schema={new[1]}", file=sys.stderr)


if __name__ == "__main__":
    require(len(sys.argv) == 1, "no profile arguments allowed")
    data = json.loads(sys.stdin.readline())
    require(isinstance(data, list) and len(data) in (4, 7), "invalid driver")
    run(data)
