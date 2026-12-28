"""CTSK 10 design candidate. No file opener, registration or version publication."""
from hashlib import sha256
from pathlib import Path
import json
import re
import sqlite3

HERE = Path(__file__).resolve().parent
V9 = "e13fc02ad04aea5245afd51eee28d562be66bcaaa0d2a4eac1cc6230656624c1"
FILES = ("upgrade.sql", "identity.sql", "assignment.sql")
OLD = ("dispatch_gates", "dispatch_receipts")
ACTIONS = ("INSERT", "UPDATE", "DELETE")


def require(condition, why):
    if not condition:
        raise ValueError(why)


def schema(db):
    return [(kind, name, table, sql.replace("\r\n", "\n") if sql else sql)
            for kind, name, table, sql in db.execute(
                "SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name")]


def fingerprint(rows):
    return sha256(json.dumps(rows, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()


def tables(db):
    return [name for name, in db.execute("""
        SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
            AND name NOT GLOB 'sqlite_*' ORDER BY name""")]


def statements(source):
    # executescript would silently commit the caller's transaction.
    statement = ""
    for line in (HERE / source).read_text(encoding="utf-8").splitlines(True):
        statement += line
        if sqlite3.complete_statement(statement):
            yield statement
            statement = ""
    require(not statement.strip(), "incomplete candidate statement")


def check_copy(db, table):
    for lhs, rhs in ((table, "next_" + table), ("next_" + table, table)):
        diff = db.execute(f"SELECT rowid,* FROM {lhs} EXCEPT SELECT rowid,* FROM {rhs} LIMIT 1")
        require(diff.fetchone() is None, "changed dispatch row")


def validate(db, before):
    rows = schema(db)
    # All pre-existing triggers and unrelated objects must survive verbatim.
    keep = {r for r in before if r[1] not in (*OLD, "dispatch_open", "dispatch_blocked")}
    require(keep.issubset(set(rows)), "lost or mutated previous schema object")
    guards = {r[1] for r in rows if r[0] == "trigger" and r[1].startswith("writer10_")}
    require(guards == {f"writer10_{t}_{op}" for t in tables(db) for op in ACTIONS},
            "incomplete writer fence")
    require(db.execute("PRAGMA foreign_key_check").fetchone() is None, "broken reference")
    require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "corrupt database")
    actual = fingerprint(rows)
    require(actual == (HERE / "schema.sha256").read_text(encoding="ascii").strip(),
            f"unexpected candidate schema: {actual}")


def install(db, stage=lambda name: None):
    """Apply only to the locked synthetic CTSK 9 clone inside BEGIN IMMEDIATE."""
    require(db.in_transaction, "caller transaction missing")
    for name, expected in (("application_id", 0x4354534B), ("user_version", 9),
                           ("foreign_keys", 1), ("recursive_triggers", 1),
                           ("trusted_schema", 0)):
        require(db.execute(f"PRAGMA {name}").fetchone() == (expected,), name)
    require(db.execute("SELECT ctsk8_writer(),ctsk9_writer(),ctsk10_writer()").fetchone()
            == (1, 1, 1), "missing writer")
    require(not db.execute("SELECT 1 FROM temp.sqlite_schema").fetchone(), "temporary objects")
    before = schema(db)
    require(fingerprint(before) == V9, "not the reviewed CTSK 9 schema")
    for source in FILES:
        for statement in statements(source):
            db.execute(statement)
            if source == "upgrade.sql":
                if "CREATE TABLE next_dispatch_receipts(" in statement:
                    stage("created")
                for table in OLD:
                    if f"INSERT INTO next_{table}(" in statement:
                        check_copy(db, table)
                        stage(table)
        stage(source)
    for table in tables(db):
        require(re.fullmatch(r"[a-zA-Z0-9_]+", table), "unexpected table name")
        for op in ACTIONS:
            db.execute(f"CREATE TRIGGER writer10_{table}_{op} BEFORE {op} ON {table} "
                       "WHEN ctsk10_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END")
    validate(db, before)
    stage("verified")
