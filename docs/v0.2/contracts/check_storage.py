"""Phase 1 storage contract checks. Run with python -B check_storage.py."""
import hashlib
import json
import sqlite3
import tempfile
from contextlib import closing
from dataclasses import dataclass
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
PRIVACY = "sync_to_platform"
SCOPE = dict(**KEY, privacy_mode=PRIVACY, scope_json=encode({
    "owner_id": "owner", "source_spaces": ["space"], "source_refs": [],
    "privacy_mode": PRIVACY, "policy_revision": 1,
}))


# Trusted fixture input, standing in for a verified OS-protected profile entry.
@dataclass(frozen=True)
class Profile:
    owner_id: str
    mode: str
    authorized: bool = True


TABLES = (
    "spaces", "sessions", "messages", "context_compactions", "tasks",
    "tool_journal", "approvals", "deliverables", "feedback_events",
    "evidence_candidates", "memories", "session_summaries", "skills",
    "audit_logs", "event_outbox",
)


def bind_connection(db, profile, root_owner):
    """Simulate admission after file identity checks. Never expose a failed connection."""
    if profile is None:
        raise PermissionError("ERR_PROFILE_UNBOUND")
    if (not root_owner or profile.owner_id != root_owner
            or profile.mode not in ("personal", "enterprise")
            or one(db, "SELECT count(*) FROM temp.sqlite_schema WHERE type='trigger'")):
        raise PermissionError("ERR_SCOPE_INVALID")
    if profile.mode == "enterprise" and not profile.authorized:
        raise PermissionError("ERR_AUTH_REQUIRED")
    db.execute("PRAGMA foreign_keys=ON")
    db.execute("PRAGMA recursive_triggers=ON")
    assert one(db, "PRAGMA foreign_keys") == one(db, "PRAGMA recursive_triggers") == 1
    assert {row[0] for row in db.execute(
        "SELECT name FROM pragma_table_list WHERE schema='main' AND strict=1")} == set(TABLES)
    db.set_authorizer(lambda code, *_: sqlite3.SQLITE_DENY if code in (
        sqlite3.SQLITE_ATTACH, sqlite3.SQLITE_DETACH) else sqlite3.SQLITE_OK)
    db.create_function("bound_owner", 0, lambda: profile.owner_id)
    db.create_function("bound_mode", 0, lambda: profile.mode)
    # Identifiers come from TABLES, never from a profile or request.
    for table in TABLES:
        invalid = "owner_id IS NOT bound_owner()"
        scoped = table not in ("spaces", "approvals")
        if scoped:
            invalid += " OR json_extract(scope_json,'$.owner_id') IS NOT bound_owner()"
        if one(db, f"SELECT EXISTS(SELECT 1 FROM main.{table} WHERE {invalid})"):
            raise PermissionError("ERR_SCOPE_INVALID")
    if profile.mode == "personal" and one(db, """SELECT EXISTS(
            SELECT 1 FROM main.event_outbox WHERE destination='platform_audit')"""):
        raise PermissionError("ERR_SCOPE_INVALID")

    for table in TABLES:
        for op in ("INSERT", "UPDATE", "DELETE"):
            bad = []
            if op != "INSERT":
                bad.append("OLD.owner_id IS NOT bound_owner()")
            if op != "DELETE":
                bad.append("NEW.owner_id IS NOT bound_owner()")
                if table not in ("spaces", "approvals"):
                    bad.append("json_extract(NEW.scope_json,'$.owner_id') IS NOT bound_owner()")
                if table == "event_outbox":
                    bad.append("(NEW.destination='platform_audit' AND bound_mode() IS NOT 'enterprise')")
            if op == "UPDATE":
                bad.append("NEW.space_id IS NOT OLD.space_id")
            db.execute(f"""CREATE TEMP TRIGGER profile_{table}_{op}
                BEFORE {op} ON main.{table} WHEN {' OR '.join(bad)}
                BEGIN SELECT RAISE(ABORT,'profile boundary'); END""")
    assert one(db, "SELECT count(*) FROM temp.sqlite_schema WHERE type='trigger'") == 3 * len(TABLES)


def init(db):
    db.executescript((Path(__file__).resolve().parents[3] / "crates/agent-storage/migrations/001-base.sql").read_text(encoding="utf-8"))
    assert one(db, "PRAGMA foreign_keys") == 1
    assert one(db, "SELECT count(*) FROM pragma_table_list WHERE strict=1") == 15
    assert one(db, "SELECT count(*) FROM pragma_table_list WHERE type='virtual'") == 2


def bootstrap(db, mode="enterprise"):
    init(db)
    bind_connection(db, Profile("owner", mode), "owner")
    insert(db, "spaces", **KEY, privacy_mode=PRIVACY, manifest_json="{}",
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


def platform_event(event, public_id):
    payload = dict(event_id=public_id, tool_category="file", decision="allow",
                   duration_bucket="lt_100ms")
    return dict(event, event_type="platform.audit", destination="platform_audit",
                audience="governance", payload_json=encode(payload))


def delivery(db):
    event = dict(**SCOPE, event_id="event", event_type="task.progress", audience="owner", payload_json="{}")
    insert(db, "event_outbox", **event, destination="sse", seq=1)
    insert(db, "event_outbox", **platform_event(event, "public-1"))
    cas(db, """UPDATE event_outbox SET state='acked',acknowledged_at_ms=10
               WHERE destination='platform_audit'""")
    assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='sse'") == 1
    reject(db, lambda: db.execute("DELETE FROM event_outbox WHERE destination='sse'"))
    event["event_id"] = "next"
    reject(db, lambda: insert(db, "event_outbox", **event, destination="sse", seq=3))
    insert(db, "event_outbox", **event, destination="sse", seq=2)
    insert(db, "event_outbox", **platform_event(event, "public-2"))
    cas(db, "UPDATE spaces SET trimmed_through=2")
    assert db.execute("SELECT head_seq,trimmed_through FROM spaces").fetchone() == (2, 2)
    assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='sse'") == 0
    cas(db, "UPDATE spaces SET privacy_mode='local_only',policy_revision=2")
    assert one(db, "SELECT state FROM event_outbox WHERE event_id='next'") == "cancelled"
    event["event_id"] = "blocked"
    reject(db, lambda: insert(db, "event_outbox", **platform_event(event, "public-3")))


def denied_binding(db, profile, root_owner, reason):
    try:
        bind_connection(db, profile, root_owner)
    except PermissionError as error:
        assert str(error) == reason
    else:
        raise AssertionError("Unexpected workspace admission")


def personal_first_open():
    with closing(sqlite3.connect(":memory:")) as db:
        init(db)
        bind_connection(db, Profile("owner", "personal"), "owner")

        def open_default():
            with db:
                existing = db.execute("""
                    SELECT s.space_id, t.session_id
                    FROM spaces s JOIN sessions t USING(owner_id,space_id)
                    WHERE s.owner_id=? AND s.operation_id='initialize'
                    ORDER BY t.created_at_ms,t.session_id LIMIT 1""", (KEY["owner_id"],)).fetchone()
                if existing:
                    return existing
                insert(db, "spaces", **KEY, privacy_mode=PRIVACY, manifest_json="{}",
                       operation_id="initialize", origin_device_id="device")
                insert(db, "sessions", **SCOPE, session_id="first")
                return KEY["space_id"], "first"

        assert open_default() == ("space", "first")
        assert open_default() == ("space", "first")
        assert one(db, "SELECT count(*) FROM spaces") == 1
        assert one(db, "SELECT count(*) FROM sessions") == 1
        assert one(db, "SELECT permission_ceiling_json FROM sessions") == "{}"
        assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='platform_audit'") == 0


def stale_approval():
    # Reopening the same owner's DB does not restore a prior session's execution permit.
    with tempfile.TemporaryDirectory(prefix="agent-approval-") as folder:
        database = Path(folder) / "test.db"
        with closing(sqlite3.connect(database)) as db:
            with db:
                bootstrap(db)
                action(db, "unconsumed", "file.stat", {"ref": "sample"})
                approve(db, "unconsumed")
        with closing(sqlite3.connect(database)) as db:
            bind_connection(db, Profile("owner", "enterprise"), "owner")
            with db:
                cas(db, """UPDATE approvals SET state='invalidated'
                           WHERE owner_id=? AND space_id=? AND execution_id=? AND state='approved'""",
                    "owner", "space", "unconsumed")
                transition(db, "unconsumed", "pending_approval", "denied")
            assert one(db, "SELECT decided_at_ms FROM approvals") == 10
            assert one(db, "SELECT count(*) FROM approvals WHERE state='approved'") == 0
            reject(db, lambda: transition(db, "unconsumed", "denied", "dispatched"))


def route_bound_plan():
    """Storage projection only. No credentials, provider clients or network calls."""
    original = dict(mode="personal", owner_id="owner", session_epoch=1, config_revision=1,
                    backend="direct_api", endpoint_id="same-target", provider="openai",
                    auth_method="chatgpt_oauth", billing_source="chatgpt_plan")
    attempt = dict(request_id="request", attempt_id="attempt", purpose="space_reasoning",
                   model_alias="selected", route=original)
    args = {"ref": "sample"}
    call = dict(tool_call_id="call-bound", name="file.stat", arguments_json=encode(args))
    with closing(sqlite3.connect(":memory:")) as db:
        with db:
            bootstrap(db, mode="personal")
            insert(db, "audit_logs", **SCOPE, audit_id="model.attempt:attempt", task_id="task",
                   event_type="model.attempt", payload_json=encode(attempt))
        with db:
            insert(db, "messages", **SCOPE, session_id="session", message_id="plan", turn_id="turn",
                   ordinal=1, role="assistant", body_json="{}", plan_json=encode([call]),
                   operation_id="plan-op", origin_device_id="pc")
            action(db, "bound", "file.stat", args)
            link = dict(attempt_audit_id="model.attempt:attempt", plan_message_id="plan",
                        request_hash=one(db, "SELECT request_hash FROM tool_journal"))
            insert(db, "audit_logs", **SCOPE, audit_id="tool.route:bound", task_id="task",
                   execution_id="bound", event_type="tool.route", payload_json=encode(link))
            approve(db, "bound")

        # The fixture has a single root and one complete call. Reuse the original
        # journal identity even if the currently selected account or billing changes.
        rows = db.execute("""
            SELECT a.payload_json, m.plan_json, j.tool_call_id
              FROM tool_journal j
              JOIN audit_logs l USING (owner_id,space_id,task_id,execution_id)
              JOIN audit_logs a ON a.owner_id=j.owner_id AND a.space_id=j.space_id
               AND a.task_id=j.task_id AND a.audit_id=json_extract(l.payload_json,'$.attempt_audit_id')
              JOIN messages m ON m.owner_id=j.owner_id AND m.space_id=j.space_id
               AND m.session_id=j.session_id AND m.turn_id=j.turn_id
               AND m.message_id=json_extract(l.payload_json,'$.plan_message_id')
             WHERE j.owner_id=? AND j.space_id=? AND j.execution_id=?
               AND l.event_type='tool.route' AND a.event_type='model.attempt'
               AND j.request_hash=json_extract(l.payload_json,'$.request_hash')
        """, ("owner", "space", "bound")).fetchall()
        assert len(rows) == 1
        payload, plan, tool_call_id = rows[0]
        assert json.loads(plan) == [call] and call["tool_call_id"] == tool_call_id
        assert json.loads(payload) == attempt
        assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='platform_audit'") == 0
        reject(db, lambda: db.execute("UPDATE audit_logs SET payload_json='{}'"))

        frozen = json.loads(payload)["route"]

        def resume(current):
            if set(frozen) != set(original) or frozen != current:
                cas(db, """UPDATE approvals SET state='invalidated'
                           WHERE owner_id=? AND space_id=? AND execution_id=? AND state='approved'""",
                    "owner", "space", "bound")
                transition(db, "bound", "pending_approval", "denied")
            else:
                consume(db, "bound")

        # The trusted resolver normally rejects unsupported combinations earlier.
        # Exercise the storage comparison independently, including malformed input.
        without_auth = {k: v for k, v in original.items() if k != "auth_method"}
        cases = (original, without_auth, dict(original, config_revision=2),
                 dict(original, provider="google"), dict(original, auth_method="api_key"),
                 dict(original, billing_source="api_project"), dict(original, session_epoch=2),
                 dict(original, auth_method="api_key", billing_source="api_project", config_revision=2))
        for current in cases:
            assert frozen["endpoint_id"] == current["endpoint_id"]
            db.execute("SAVEPOINT route_check")
            resume(current)
            if current is original:
                assert one(db, "SELECT state FROM approvals") == "consumed"
                assert one(db, "SELECT state FROM tool_journal") == "dispatched"
            else:
                assert one(db, "SELECT state FROM approvals") == "invalidated"
                assert one(db, "SELECT state FROM tool_journal") == "denied"
                reject(db, lambda: transition(db, "bound", "denied", "dispatched"))
            db.execute("ROLLBACK TO route_check")
            db.execute("RELEASE route_check")


def profile_isolation():
    personal = Profile("p1", "personal")
    enterprise = Profile("e1", "enterprise")
    # The same space and event IDs can exist in separate profile databases.
    for profile in (personal, enterprise, Profile("e2", "enterprise")):
        with closing(sqlite3.connect(":memory:")) as db:
            init(db)
            bind_connection(db, profile, profile.owner_id)
            owner = profile.owner_id
            space = dict(owner_id=owner, space_id="shared-name", privacy_mode=PRIVACY,
                         manifest_json="{}", operation_id="create", origin_device_id="pc")
            insert(db, "spaces", **space)
            other = "p1" if owner != "p1" else "e1"
            reject(db, lambda: insert(db, "spaces", **dict(space, owner_id=other)))
            reject(db, lambda: db.execute("UPDATE spaces SET owner_id=?", (other,)))
            reject(db, lambda: db.execute("UPDATE spaces SET space_id='different'"))
            scope = dict(owner_id=owner, source_spaces=["shared-name"], source_refs=[],
                         privacy_mode=PRIVACY, policy_revision=1)
            event = dict(owner_id=owner, space_id="shared-name", privacy_mode=PRIVACY,
                         scope_json=encode(scope), event_id="event", event_type="task.progress",
                         audience=owner, payload_json="{}")
            reject(db, lambda: insert(db, "event_outbox", **dict(
                event, scope_json=encode(dict(scope, owner_id=other))), destination="local"))
            insert(db, "event_outbox", **event, destination="local")
            insert(db, "event_outbox", **event, destination="sse", seq=1)
            insert(db, "audit_logs", owner_id=owner, space_id="shared-name", audit_id="audit",
                   privacy_mode=PRIVACY, scope_json=encode(scope), event_type="task.progress",
                   payload_json="{}")
            audit = platform_event(event, "projection")
            secret = dict(audit, event_id="private", privacy_mode="local_only",
                          scope_json=encode(dict(scope, privacy_mode="local_only")))
            reject(db, lambda: insert(db, "event_outbox", **secret))
            if profile.mode == "personal":
                reject(db, lambda: insert(db, "event_outbox", **audit))
            else:
                insert(db, "event_outbox", **audit)
            assert one(db, "SELECT count(*) FROM event_outbox WHERE destination='platform_audit'") == (
                1 if profile.mode == "enterprise" else 0)
            assert one(db, "SELECT count(*) FROM event_outbox WHERE destination IN ('local','sse')") == 2
            assert one(db, "SELECT count(*) FROM audit_logs") == 1
            assert one(db, "SELECT count(*) FROM spaces WHERE owner_id=?", other) == 0
            denied_binding(db, enterprise, "e1", "ERR_SCOPE_INVALID")
            try:
                db.execute("ATTACH DATABASE ':memory:' AS other")
            except sqlite3.DatabaseError as error:
                assert error.sqlite_errorcode == sqlite3.SQLITE_AUTH
            else:
                raise AssertionError("Cross-profile attachment was allowed")
            assert not db.execute("PRAGMA foreign_key_check").fetchall()
            db.commit()
            with closing(sqlite3.connect(":memory:")) as reopened:
                db.backup(reopened)
                assert one(reopened, "SELECT count(*) FROM temp.sqlite_schema WHERE type='trigger'") == 0
                bind_connection(reopened, profile, owner)
                reject(reopened, lambda: insert(reopened, "spaces", **dict(space, owner_id=other)))
                if profile.mode == "personal":
                    reject(reopened, lambda: insert(reopened, "event_outbox", **audit))


def legacy_isolation():
    # Existing rows are evidence to verify, never an authority to generate a profile.
    confirmed = Profile("old", "enterprise")
    cases = (
        ("original", None, "old", "ERR_PROFILE_UNBOUND"),
        ("original", Profile("old", "enterprise", False), "old", "ERR_AUTH_REQUIRED"),
        ("original", confirmed, "different", "ERR_SCOPE_INVALID"),
        ("original", Profile("someone", "enterprise"), "someone", "ERR_SCOPE_INVALID"),
        ("mixed", confirmed, "old", "ERR_SCOPE_INVALID"),
        ("old-audit", Profile("old", "personal"), "old", "ERR_SCOPE_INVALID"),
        ("original", confirmed, "old", None),
    )
    for fixture, profile, root, reason in cases:
        with closing(sqlite3.connect(":memory:")) as db:
            init(db)
            for owner in (("old", "other") if fixture == "mixed" else ("old",)):
                insert(db, "spaces", owner_id=owner, space_id="s", privacy_mode=PRIVACY,
                       manifest_json="{}", operation_id="op", origin_device_id="device")
            if fixture == "old-audit":
                event = dict(owner_id="old", space_id="s", event_id="old-event", privacy_mode=PRIVACY,
                             scope_json=encode(dict(owner_id="old", source_spaces=["s"],
                                                    source_refs=[], privacy_mode=PRIVACY, policy_revision=1)))
                insert(db, "event_outbox", **platform_event(event, "old-projection"))
            db.commit()
            before = db.total_changes
            if reason:
                denied_binding(db, profile, root, reason)
            else:
                # An independently confirmed matching profile can reopen the unchanged database.
                bind_connection(db, profile, root)
            assert db.total_changes == before


def review_migration():
    migration = (Path(__file__).resolve().parents[3] / "crates" / "agent-storage"
                 / "migrations" / "002-review.sql").read_text(encoding="utf-8")
    with closing(sqlite3.connect(":memory:")) as db:
        bootstrap(db)
        db.commit()
        before = db.execute("SELECT * FROM tasks").fetchone()
        assert before and one(db, "PRAGMA user_version") == 1
        db.executescript("BEGIN IMMEDIATE;\n" + migration + "\nROLLBACK;")
        assert one(db, "PRAGMA user_version") == 1
        assert db.execute("SELECT * FROM tasks").fetchone() == before
        db.executescript("BEGIN IMMEDIATE;\n" + migration + "\nCOMMIT;")
        assert one(db, "PRAGMA user_version") == 2
        assert db.execute("SELECT * FROM tasks").fetchone() == (*before, None, None)
        assert one(db, "SELECT count(*) FROM pragma_table_list WHERE strict=1") == 15
        assert one(db, "SELECT count(*) FROM pragma_table_list WHERE type='virtual'") == 2
        reject(db, lambda: db.execute("UPDATE tasks SET review_json='{}'"))
        reject(db, lambda: db.execute("UPDATE tasks SET budget_json='{}'"))
        assert not db.execute("PRAGMA foreign_key_check").fetchall()
        assert one(db, "PRAGMA integrity_check") == "ok"


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    for check in (personal_first_open, profile_isolation, legacy_isolation, stale_approval, route_bound_plan, review_migration):
        check()
        print(check.__name__, "OK")
    with closing(sqlite3.connect(":memory:")) as connection:
        for check in (bootstrap, ptc, publication, delivery):
            with connection:
                check(connection)
            print(check.__name__, "OK")
        assert not connection.execute("PRAGMA foreign_key_check").fetchall()
        assert one(connection, "PRAGMA integrity_check") == "ok"
        print("SQLite", sqlite3.sqlite_version, "foreign keys and integrity OK")
