"""Phase 1 storage contract checks. Run with python -B check_storage.py."""
import hashlib
import json
import sqlite3
from contextlib import closing
from pathlib import Path


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def digest(value):
    return hashlib.sha256(encode(value).encode()).hexdigest()


def insert(db, table, **values):
    # Column names and table names are fixed by these fixtures.
    fields = ",".join(values)
    marks = ",".join("?" for _ in values)
    db.execute(f"INSERT INTO {table} ({fields}) VALUES ({marks})", tuple(values.values()))


def reject(db, action):
    db.execute("SAVEPOINT negative")
    try:
        action()
    except sqlite3.IntegrityError:
        return
    else:
        raise AssertionError("Expected an integrity failure")
    finally:
        db.execute("ROLLBACK TO negative")
        db.execute("RELEASE negative")


def one(db, sql, *args):
    return db.execute(sql, args).fetchone()[0]


def cas(db, sql, *args):
    if db.execute(sql, args).rowcount != 1:
        raise AssertionError("Expected exactly one changed row")


KEY = {"owner_id": "owner", "space_id": "space"}
MODE = "sync_to_platform"
SCOPE = dict(**KEY, privacy_mode=MODE, scope_json=encode({
    "owner_id": "owner", "source_spaces": ["space"], "source_refs": [],
    "privacy_mode": MODE, "policy_revision": 1,
}))


def bootstrap(db):
    db.executescript(Path(__file__).with_name("schema.sql").read_text(encoding="utf-8"))
    assert one(db, "PRAGMA foreign_keys") == 1
    assert one(db, "SELECT count(*) FROM pragma_table_list WHERE strict=1") == 15
    assert one(db, "SELECT count(*) FROM pragma_table_list WHERE type='virtual'") == 2
    insert(db, "spaces", **KEY, privacy_mode=MODE, manifest_json="{}",
           operation_id="op", origin_device_id="pc")
    insert(db, "sessions", **SCOPE, session_id="session")
    criterion = {"criterion_id": "report", "kind": "human", "required": True,
                 "rule": {"prompt": "Approve the report?"}, "scope": json.loads(SCOPE["scope_json"])}
    acceptance = {"revision": 1, "criteria": [criterion], "scope": criterion["scope"]}
    insert(db, "tasks", **SCOPE, task_id="task", session_id="session",
           root_space_id="space", root_task_id="task", state="running",
           goal="prepare report", acceptance_json=encode(acceptance))


def action(db, key, tool, args, parent=None, ordinal=None, **extra):
    request = dict(tool_name=tool, tool_version="1", arguments=args, target_refs=[])
    insert(db, "tool_journal", **SCOPE, task_id="task", session_id="session",
           turn_id="turn", step=1, execution_id=key, parent_execution_id=parent,
           call_ordinal=ordinal, tool_call_id=None if parent else "call-" + key,
           tool_name=tool, tool_version="1", request_json=encode(args),
           request_hash=digest(request), policy_revision=1, idempotency_key="key-" + key, **extra)


def transition(db, key, before, after):
    cas(db, "UPDATE tool_journal SET state=? WHERE execution_id=? AND state=?", after, key, before)


def finish(db, key, before="dispatched", after="completed"):
    result = {"ref": key}
    cas(db, """UPDATE tool_journal SET state=?,result_json=?,result_hash=?
               WHERE execution_id=? AND state=?""", after, encode(result), digest(result), key, before)


def approve(db, key):
    transition(db, key, "planned", "pending_approval")
    frozen = dict(**KEY, approval_id="a-" + key, execution_id=key, actor_id="owner",
                  request_hash=one(db, "SELECT request_hash FROM tool_journal WHERE execution_id=?", key),
                  policy_revision=1, expires_at_ms=100)
    insert(db, "approvals", **frozen, challenge_hash=digest(frozen), created_at_ms=1)
    cas(db, """UPDATE approvals SET state='approved',decided_at_ms=10
               WHERE execution_id=? AND state='pending' AND expires_at_ms>10""", key)


def consume(db, key):
    cas(db, """UPDATE approvals SET state='consumed',consumed_at_ms=11
               WHERE execution_id=? AND state='approved' AND expires_at_ms>11""", key)
    transition(db, key, "pending_approval", "dispatched")


def ptc(db):
    action(db, "vm", "run_code", {"input": {}, "source": "return input;"},
           script_ref="script", script_hash=digest("return input;"), vm_version="1", toolset_version="1")
    transition(db, "vm", "planned", "dispatched")
    for n in (1, 2, 3):
        key = str(n)
        action(db, key, "file.stat", {"ref": "file"}, "vm", n)
        if n < 3:
            transition(db, key, "planned", "dispatched")
            finish(db, key)
    reject(db, lambda: action(db, "dup", "file.stat", {}, "vm", 2))
    reject(db, lambda: action(db, "bad", "file.stat", {}, "vm", None))
    approve(db, "3")
    transition(db, "vm", "dispatched", "suspended")
    reject(db, lambda: action(db, "late", "file.stat", {}, "vm", 4))
    reject(db, lambda: transition(db, "3", "pending_approval", "dispatched"))
    reject(db, lambda: db.execute("UPDATE approvals SET state='consumed',consumed_at_ms=100"))
    db.execute("SAVEPOINT interrupted")
    db.execute("UPDATE spaces SET policy_revision=2")
    reject(db, lambda: consume(db, "3"))
    db.execute("ROLLBACK TO interrupted")
    consume(db, "3")
    db.execute("ROLLBACK TO interrupted")
    db.execute("RELEASE interrupted")
    assert one(db, "SELECT state FROM approvals") == "approved"
    assert one(db, "SELECT state FROM tool_journal WHERE execution_id='3'") == "pending_approval"
    consume(db, "3")
    assert db.execute("UPDATE approvals SET state='consumed' WHERE state='approved'").rowcount == 0
    finish(db, "3")
    finish(db, "vm", "suspended", "partial")
    reject(db, lambda: transition(db, "vm", "partial", "dispatched"))
    assert one(db, "SELECT count(*) FROM tool_journal WHERE state='completed'") == 3
    action(db, "unknown", "external.fixture", {})
    transition(db, "unknown", "planned", "dispatched")
    transition(db, "unknown", "dispatched", "needs_review")
    reject(db, lambda: transition(db, "unknown", "needs_review", "dispatched"))


def publication(db):
    package = dict(slug="report", version=1, package_hash=digest("package"),
                   previous_active_version=None)
    insert(db, "skills", **SCOPE, slug="report", version=1, search_tokens="报表 报 表")
    action(db, "pub", "skill.publish", package)
    cas(db, "UPDATE skills SET state='frozen',package_hash=?", package["package_hash"])
    reject(db, lambda: db.execute("UPDATE skills SET package_hash=?", (digest("other"),)))
    approve(db, "pub")
    cas(db, "UPDATE skills SET state='approved',approval_id='a-pub'")
    consume(db, "pub")
    cas(db, "UPDATE skills SET state='publishing',archive_ref='archive',publish_id='pub'")
    assert one(db, "SELECT count(*) FROM skill_fts") == 0
    cas(db, "UPDATE skills SET state='active'")
    finish(db, "pub")
    assert one(db, "SELECT count(*) FROM skill_fts WHERE skill_fts MATCH '报表'") == 1
    cas(db, "UPDATE skills SET quality_state='quarantined',quality_revision=1")
    assert one(db, "SELECT count(*) FROM skill_fts") == 0
    assert one(db, "SELECT state FROM skills") == "active"
    insert(db, "feedback_events", **SCOPE, event_id="e", event_type="setting", payload_json="{}")
    entry = dict(**SCOPE, memory_id="m", scope_id="space", slot_key="format",
                 value_json=encode("表格"), value_hash=digest("表格"), origin="explicit_default",
                 source_event_id="e", is_head=1, search_tokens="表格 表 格", origin_device_id="pc")
    insert(db, "memories", **entry, profile_revision=1, state="current", operation_id="m1")
    assert one(db, "SELECT count(*) FROM memories_fts WHERE memories_fts MATCH '表格'") == 1
    cas(db, "UPDATE memories SET is_head=0")
    insert(db, "memories", **entry, revision=2, base_revision=1, profile_revision=2,
           state="revoked", operation_id="m2")
    assert one(db, "SELECT count(*) FROM memories_fts") == 0


def delivery(db):
    event = dict(**SCOPE, event_id="event", event_type="task.progress", audience="owner", payload_json="{}")
    insert(db, "event_outbox", **event, destination="sse", seq=1)
    insert(db, "event_outbox", **event, destination="platform_audit")
    cas(db, """UPDATE event_outbox SET state='acked',acknowledged_at_ms=10
               WHERE destination='platform_audit'""")
    assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='sse'") == 1
    reject(db, lambda: db.execute("DELETE FROM event_outbox WHERE destination='sse'"))
    event["event_id"] = "next"
    reject(db, lambda: insert(db, "event_outbox", **event, destination="sse", seq=3))
    insert(db, "event_outbox", **event, destination="sse", seq=2)
    insert(db, "event_outbox", **event, destination="platform_audit")
    cas(db, "UPDATE spaces SET trimmed_through=2")
    assert db.execute("SELECT head_seq,trimmed_through FROM spaces").fetchone() == (2, 2)
    assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='sse'") == 0
    cas(db, "UPDATE spaces SET privacy_mode='local_only',policy_revision=2")
    assert one(db, "SELECT state FROM event_outbox WHERE event_id='next'") == "cancelled"
    event["event_id"] = "blocked"
    reject(db, lambda: insert(db, "event_outbox", **event, destination="platform_audit"))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    with closing(sqlite3.connect(":memory:")) as connection:
        for check in (bootstrap, ptc, publication, delivery):
            with connection:
                check(connection)
            print(check.__name__, "OK")
        assert not connection.execute("PRAGMA foreign_key_check").fetchall()
        assert one(connection, "PRAGMA integrity_check") == "ok"
        print("SQLite", sqlite3.sqlite_version, "foreign keys and integrity OK")
