"""Offline CTSK 9 candidate, for a schema-verified disposable CTSK 8 clone only.

No path opener, writer registration, commit, downgrade or version change here.
The drill owns all of these and compares the complete schema to a reference.
"""

import re
import sqlite3
from pathlib import Path


_TABLES = ("personal_inference", "api_rounds")
_OPS = ("INSERT", "UPDATE", "DELETE")
_DEPENDENCIES = {
    *_TABLES, "personal_single_active", "personal_recent",
    "personal_inference_admit", "personal_inference_fixed", "personal_inference_finish",
    "personal_inference_keep", "personal_text_transition", "api_round_keep",
    "api_round_fixed", "api_round_admit", "dispatch_api",
    *(f"writer8_{name}_{op}" for name in _TABLES for op in _OPS),
}


def _require(ok, message):
    if not ok:
        raise ValueError(message)


def _check_dependencies(db):
    rows = list(db.execute("""
        SELECT type,name,sql FROM main.sqlite_schema
        WHERE tbl_name IN ('personal_inference','api_rounds') AND sql IS NOT NULL
           OR instr(lower(sql),'personal_inference') OR instr(lower(sql),'api_rounds')
        ORDER BY rowid"""))
    _require({row[1] for row in rows} == _DEPENDENCIES, "unexpected CTSK 8 dependency")
    refs = list(db.execute("""
        SELECT t.name,f.[table],f.[from],f.[to]
        FROM pragma_table_list t JOIN pragma_foreign_key_list(t.name) f
        WHERE t.schema='main' AND t.type='table'
          AND f.[table] IN ('personal_inference','api_rounds') ORDER BY f.seq"""))
    _require([tuple(r) for r in refs] == [
        ("api_rounds", "personal_inference", k, k) for k in ("owner_id", "task_id")
    ], "unexpected model foreign key")
    return rows


def _statements():
    # Python's executescript() can commit an ongoing transaction implicitly.
    sql = ""
    for line in Path(__file__).with_name("candidate.sql").read_text(encoding="utf-8").splitlines(True):
        sql += line
        if sqlite3.complete_statement(sql):
            yield sql
            sql = ""
    _require(not sql.strip(), "incomplete candidate DDL")


def _guards(db):
    tables = [r[0] for r in db.execute("""
        SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
          AND name NOT GLOB 'sqlite_*' ORDER BY name""")]
    for table in tables:
        _require(re.fullmatch("[a-zA-Z0-9_]+", table), "unsafe table name")
        for op in _OPS:
            db.execute(f"""CREATE TRIGGER writer9_{table}_{op} BEFORE {op} ON {table}
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END""")
        if table in ("history_operations", "history_policy", "history_attempts",
                     "history_turns", "history_sources"):
            for op in ("UPDATE", "DELETE"):
                db.execute(f"""CREATE TRIGGER locked_{table}_{op} BEFORE {op} ON {table}
                    BEGIN SELECT RAISE(ABORT,'immutable history record'); END""")


def migrate(db, checkpoint=lambda phase: None):
    """Apply the candidate in the caller's IMMEDIATE transaction or raise."""
    _require(db.in_transaction, "exclusive drill transaction required")
    for name, value in (("application_id", 0x4354534B), ("user_version", 8),
                        ("foreign_keys", 1), ("recursive_triggers", 1)):
        _require(db.execute(f"PRAGMA {name}").fetchone()[0] == value, f"expected {name}={value}")
    _require(tuple(db.execute("SELECT ctsk8_writer(),ctsk9_writer()").fetchone()) == (1, 1),
             "both writer functions required")
    _require(db.execute("SELECT count(*) FROM temp.sqlite_schema").fetchone()[0] == 0,
             "temporary schema not empty")
    schema = _check_dependencies(db)
    definitions = {name: sql for kind, name, sql in schema if kind == "table"}
    before = "json_extract(scope_json,'$.privacy_mode') IS 'local_only'"
    _require(definitions[_TABLES[0]].count(before) == 1, "unrecognized CTSK 8 scope")
    after = ("coalesce(json_extract(scope_json,'$.privacy_mode') IN "
             "('local_only','conversation_reuse_v1'),0)")
    parent = definitions[_TABLES[0]].replace(before, after)
    child = definitions[_TABLES[1]]
    _require(child.count("REFERENCES personal_inference(") == 1, "unknown api_rounds binding")
    db.execute(parent.replace("CREATE TABLE personal_inference ", "CREATE TABLE next_inference ", 1))
    db.execute(child.replace("CREATE TABLE api_rounds(", "CREATE TABLE next_rounds(", 1)
               .replace("REFERENCES personal_inference(", "REFERENCES next_inference("))
    checkpoint("after_create")
    for old, new, phase in (("personal_inference", "next_inference", "after_copy_parent"),
                            ("api_rounds", "next_rounds", "after_copy_child")):
        columns = ",".join(r[1] for r in db.execute(f"PRAGMA table_info({old})"))
        db.execute(f"INSERT INTO {new}(rowid,{columns}) SELECT rowid,{columns} FROM {old}")
        for source, target in ((old, new), (new, old)):
            diff = db.execute(f"""SELECT rowid,* FROM {source}
                               EXCEPT SELECT rowid,* FROM {target} LIMIT 1""").fetchone()
            _require(diff is None, f"copy mismatch for {old}")
        checkpoint(phase)
    db.execute("DROP TRIGGER personal_text_transition")
    db.execute("DROP TABLE api_rounds")
    db.execute("DROP TABLE personal_inference")
    db.execute("ALTER TABLE next_inference RENAME TO personal_inference")
    db.execute("ALTER TABLE next_rounds RENAME TO api_rounds")
    for kind, name, sql in schema:
        if kind != "table":
            db.execute(sql)
    for statement in _statements():
        db.execute(statement)
    _guards(db)
    _require(db.execute("PRAGMA foreign_key_check").fetchone() is None, "invalid migrated FK")
    checkpoint("after_schema")
