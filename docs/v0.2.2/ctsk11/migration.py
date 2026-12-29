"""Non-shipping CTSK 11 schema. Caller owns the synthetic root and the transaction."""
from contextlib import closing
from pathlib import Path
import re
import sqlite3
import sys

HERE = Path(__file__).resolve().parent
B2 = HERE.parent / "ctsk10"
sys.path.insert(0, str(B2))
try:
    import drill as old
    from candidate import ACTIONS, fingerprint, require, schema, tables
finally:
    sys.path.remove(str(B2))

V10 = "c5ab3bb200241590b8fa78c05d4f768cc211bba140cd7192782fac63bf80722d"
FILES = ("upgrade.sql", "directory.sql", "assignment.sql", "history.sql", "learning.sql")
REPLACED = {"bot_trial_admit", "bot_trial_current", "bot_enable", "bot_readback",
            "assignment_admit", "bot_dispatch_eligible", "history_eligible",
            "history_segment", "history_frozen"}


def statements(source):
    # Never executescript: it can implicitly commit the caller's transaction.
    chunk = ""
    for line in (HERE / source).read_text(encoding="utf-8").splitlines(True):
        for part in re.split(r"(?<=;)", line):
            chunk += part
            if part.endswith(";") and sqlite3.complete_statement(chunk):
                yield chunk
                chunk = ""
    require(not chunk.strip(), f"incomplete statement in {source}")


def register(db):
    db.create_function("ctsk11_writer", 0, lambda: 1)


def sandbox():
    # Python cannot declare SQLITE_INNOCUOUS. Only memory copies created here
    # may exercise the UDF-dependent writes with trusted_schema enabled.
    db = old.connect()
    register(db)
    db.create_function("ctsk9_sha256", 1, old._sha, deterministic=True)
    db.create_function("ctsk9_slice", 3, old._slice, deterministic=True)
    db.execute("PRAGMA trusted_schema=ON")
    return closing(db)


def idle(db):
    v = old.one(db, "PRAGMA user_version")
    if v not in (10, 11) or not old.idle(db):
        return False
    if old.one(db, """SELECT EXISTS(SELECT 1 FROM skills WHERE state='publishing')
        OR EXISTS(SELECT 1 FROM bot_trial_call WHERE status='running')
        OR EXISTS(SELECT 1 FROM bot_binding WHERE status IN ('pending','applied_unverified'))"""):
        return False
    return v == 10 or not old.one(db, """SELECT EXISTS(SELECT 1 FROM directory_order d
        LEFT JOIN directory_ack a USING(owner_id,space_id,epoch) WHERE a.epoch IS NULL)""")


def install(db, stage=lambda _: None):
    require(db.in_transaction, "transaction required")
    for pragma, expected in (("application_id", 0x4354534B), ("user_version", 10),
                             ("foreign_keys", 1), ("recursive_triggers", 1), ("trusted_schema", 0)):
        require(old.one(db, "PRAGMA " + pragma) == expected, pragma)
    require(db.execute("SELECT ctsk8_writer(),ctsk9_writer(),ctsk10_writer(),ctsk11_writer()")
            .fetchone() == (1, 1, 1, 1), "writer")
    require(not db.execute("SELECT 1 FROM temp.sqlite_schema").fetchone(), "shadow objects")
    before = schema(db)
    require(fingerprint(before) == V10 == old.V10 and len(tables(db)) == 66, "unrecognized CTSK 10")
    require(idle(db), "unresolved work")
    for source in FILES:
        for statement in statements(source):
            db.execute(statement)
        stage(source)
    for table in tables(db):
        require(re.fullmatch(r"[a-zA-Z0-9_]+", table), "unexpected identifier")
        for op in ACTIONS:
            db.execute(f"CREATE TRIGGER writer11_{table}_{op} BEFORE {op} ON {table} "
                       "WHEN ctsk11_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END")
    stage("fences")
    after = schema(db)
    changed = set(before) - set(after)
    require({r[1] for r in changed} == REPLACED and
            all(r[0] in ("view", "trigger") for r in changed), f"unexpected DDL drift: {changed}")
    guards = {r[1] for r in after if r[0] == "trigger" and r[1].startswith("writer11_")}
    require(guards == {f"writer11_{t}_{op}" for t in tables(db) for op in ACTIONS}, "writer coverage")
    require(not old.one(db, "SELECT EXISTS(SELECT 1 FROM legacy_bot_mismatch)"), "legacy mismatch")
    for lhs, rhs in (("history_legacy", "history_attempts"), ("history_attempts", "history_legacy")):
        cols = "owner_id,space_id,task_id,op_ref,request_digest"
        require(not db.execute(f"SELECT {cols} FROM {lhs} EXCEPT SELECT {cols} FROM {rhs}").fetchone(),
                "legacy attempt mismatch")
    expected = (HERE / "schema.sha256").read_text(encoding="ascii").strip()
    require(fingerprint(after) == expected, f"candidate fingerprint mismatch: {fingerprint(after)}")
    stage("verified")
