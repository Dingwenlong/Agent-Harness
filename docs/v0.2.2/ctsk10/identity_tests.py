"""CTSK 10, synthetic in-memory clone only. No agent, account or network access."""

import hashlib
import json
import runpy
import sqlite3
from contextlib import closing, contextmanager
from pathlib import Path
from types import SimpleNamespace


def _sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def _json(value):
    return json.dumps(value, separators=(',', ':'))


def _id(db):
    return db.execute("SELECT lower(hex(randomblob(16)))").fetchone()[0]


def operation(db, owner, space, bot_id, action, request_digest=None, target_id=None, *,
              expected=0, at=10, key=None, decision=None):
    key = key or _id(db)
    ref = _sha(_json([owner, space, action, key]))
    db.execute("""INSERT INTO bot_operation(owner_id,space_id,bot_id,registration_id,action,
               op_key,op_ref,request_digest,target_id,expected_revision,decision_digest,accepted_ms)
               VALUES(?,?,?,?,?,?,?,?,?,?,?,?)""",
               (owner, space, bot_id, _sha("test registration"), action, key, ref, request_digest or _sha(ref),
                target_id or bot_id, expected, decision or _sha("confirmation:" + ref), at))
    return ref


def _create(db, owner, bot):
    op = operation(db, owner, "", bot, "bot.create")
    db.execute("INSERT INTO bot_profile(owner_id,bot_id,label,op_ref) VALUES(?,?,'Editor',?)",
               (owner, bot, op))


def _draft(db, owner, bot, draft, revision=1, base=0):
    op = operation(db, owner, "", bot, "bot.revision.save", target_id=draft, expected=revision-1)
    role = _json(dict(role="review", instructions="inspect only", boundary={"edit": False},
                      requirements=["read"], deliverable="report"))
    db.execute("INSERT INTO bot_draft VALUES(?,?,?,?,?,?,1,?,?)",
               (owner, bot, draft, revision, base, role, _sha(_json([1, role])), op))


def _trial(db, owner, space, bot, draft, rev=1, *, channel="local", expected=0, config=None):
    trial = _id(db)
    epoch, = db.execute("SELECT control_epoch FROM bot_profile WHERE owner_id=? AND bot_id=?",
                        (owner, bot)).fetchone()
    op = operation(db, owner, space, bot, "bot.trial", target_id=trial, expected=expected)
    route = dict(channel=channel)
    if channel == "model":
        route.update(meter="single", provider="openai", billing="chatgpt_plan",
                     auth_method="chatgpt_oauth", account=_sha("trial account"),
                     config_revision=1, model="fixture")
    config = config or dict(dependencies=[], instructions="inspect", actions=["read"],
                            budget=dict(max_calls=1), route=route)
    channel = config["route"]["channel"]
    config = _json(config)
    project = db.execute("SELECT project_epoch,policy_revision FROM bot_trial_project WHERE owner_id=? AND space_id=?",
                         (owner, space)).fetchone()
    db.execute("INSERT INTO bot_trial VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,100,?)",
               (owner, space, bot, trial, draft, rev, epoch, expected, *project, config, _sha(config),
                _sha("sample"), channel, op))
    return trial


def _reserve(db, owner, space, trial, request_id, at=12):
    db.execute("""INSERT INTO bot_trial_call(owner_id,space_id,trial_id,request_id,request_digest,
               route_digest,reservation_ref,started_ms)
               SELECT owner_id,space_id,trial_id,?,?,ctsk9_sha256(json_extract(config_json,'$.route')),?,?
               FROM bot_trial WHERE owner_id=? AND space_id=? AND trial_id=?""",
               (request_id, _sha(request_id), _id(db), at, owner, space, trial))


def _settle(db, owner, request_id):
    db.execute("""UPDATE bot_trial_call SET status='completed',receipt_digest=?,finished_ms=18,
                  usage_json='{"input":8,"output":1}' WHERE owner_id=? AND request_id=?""",
               (_sha("receipt:" + request_id), owner, request_id))


def _sample(db, owner, space, trial, config):
    if config and config["route"]["channel"] == "model":
        request = _id(db)
        _reserve(db, owner, space, trial, request)
        _settle(db, owner, request)
    _finish(db, owner, space, trial)


def _finish(db, owner, space, trial):
    db.execute("""INSERT INTO bot_trial_result
               SELECT owner_id,space_id,trial_id,config_digest,?,?,'verified',20,'[]'
               FROM bot_trial WHERE owner_id=? AND space_id=? AND trial_id=?""",
               (_sha("one read"), _sha("edit denied"), owner, space, trial))


def _publish(db, owner, space, bot, trial, draft, rev=1, version=1):
    op = operation(db, owner, "", bot, "bot.revision.publish", expected=version-1, at=25)
    db.execute("INSERT INTO bot_revision VALUES(?,?,?,?,?,?,?,?,?)",
               (owner, bot, version, version-1, draft, rev, space, trial, op))


def _enable(db, owner, space, bot, trial, *, expected=0, version=1, binding=1, at=30):
    op = operation(db, owner, space, bot, "bot.binding.enable", expected=expected, at=at)
    digest, = db.execute("SELECT config_digest FROM bot_trial WHERE owner_id=? AND trial_id=?",
                         (owner, trial)).fetchone()
    db.execute("INSERT INTO bot_binding_revision VALUES(?,?,?,?,?,?,?,?)",
               (owner, space, bot, binding, version, trial, digest, op))


def _read(db, owner, space, bot, stage, *, phase=None, read_id=None, digest=None, at=None, change=None):
    phase = phase or ("applied_unverified" if stage in (1, 3) else "verified")
    result = db.execute("""INSERT INTO bot_activation
                SELECT a.owner_id,a.space_id,a.bot_id,a.change_rev,?,a.previous_rev,?,?,coalesce(?,v.config_digest),?
                FROM bot_activation a JOIN bot_binding b USING(owner_id,space_id,bot_id)
                JOIN bot_binding_revision v ON v.owner_id=a.owner_id AND v.space_id=a.space_id
                  AND v.bot_id=a.bot_id AND v.binding_rev=CASE WHEN ?>=3 THEN coalesce(a.previous_rev,a.change_rev)
                                                            ELSE a.change_rev END
                WHERE a.owner_id=? AND a.space_id=? AND a.bot_id=? AND a.stage=0
                  AND a.change_rev=coalesce(?,b.change_rev)""",
               (stage, at or 30+stage, read_id or _id(db), digest, phase, stage, owner, space, bot, change))
    _require(result.rowcount == 1, "readback missing")


def _activated(db, owner, space, bot, trial):
    _enable(db, owner, space, bot, trial)
    for stage in (1, 2):
        _read(db, owner, space, bot, stage)


def seed(db, owner, space, config=None):
    """Create a new verified binding at revision 1, both control epochs 1."""
    bot, draft = _id(db), _id(db)
    _create(db, owner, bot)
    _draft(db, owner, bot, draft)
    trial = _trial(db, owner, space, bot, draft, config=config)
    _sample(db, owner, space, trial, config)
    _publish(db, owner, space, bot, trial, draft)
    _activated(db, owner, space, bot, trial)
    return bot


def bind(db, owner, space, bot_id, config=None):
    draft, rev = db.execute("SELECT draft_id,draft_rev FROM bot_revision WHERE owner_id=? AND bot_id=? AND version=1",
                            (owner, bot_id)).fetchone()
    trial = _trial(db, owner, space, bot_id, draft, rev, config=config)
    _sample(db, owner, space, trial, config)
    _activated(db, owner, space, bot_id, trial)


def control(db, owner, space, bot_id, action):
    epoch, = db.execute("SELECT control_epoch FROM bot_binding WHERE owner_id=? AND space_id=? AND bot_id=?",
                        (owner, space, bot_id)).fetchone()
    op = operation(db, owner, space, bot_id, "bot.binding." + action, expected=epoch)
    status = {"pause": "paused", "resume": "verified", "revoke": "revoked"}[action]
    db.execute("INSERT INTO bot_control VALUES(?,?,?,?,?,?)", (owner, space, bot_id, epoch+1, status, op))


def profile_control(db, owner, bot_id, action):
    epoch, = db.execute("SELECT control_epoch FROM bot_profile WHERE owner_id=? AND bot_id=?",
                        (owner, bot_id)).fetchone()
    op = operation(db, owner, "", bot_id, "bot." + action, expected=epoch)
    status = {"pause": "paused", "resume": "active", "archive": "archived", "restore": "active"}[action]
    db.execute("INSERT INTO bot_control VALUES(?,'',?,?,?,?)", (owner, bot_id, epoch+1, status, op))


def _require(ok, detail):
    if not ok:
        raise AssertionError(detail)


@contextmanager
def _undo(db, name):
    db.execute("SAVEPOINT " + name)
    try:
        yield
    finally:
        db.execute("ROLLBACK TO " + name)
        db.execute("RELEASE " + name)


def _isolated(db):
    _require(db.execute("PRAGMA database_list").fetchone()[2] == "", "requires isolated memory clone")
    _require(db.execute("PRAGMA foreign_keys").fetchone()[0] == 1, "foreign keys disabled")
    _require(db.execute("PRAGMA recursive_triggers").fetchone()[0] == 1, "recursive triggers disabled")


def _binding(db, owner, space, bot):
    return db.execute("""SELECT binding_rev,status,control_epoch,grant_epoch FROM bot_binding
                      WHERE owner_id=? AND space_id=? AND bot_id=?""", (owner, space, bot)).fetchone()


def _check_controls(db, owner, a, b, rejects):
    bot, draft = _id(db), _id(db)
    with rejects("not home owner"):
        operation(db, _id(db), "", bot, "bot.create")
    with rejects("CHECK constraint"):
        operation(db, owner, a, bot, "bot.pause")
    _create(db, owner, bot)
    key, decision = db.execute("SELECT op_key,decision_digest FROM bot_operation WHERE bot_id=?", (bot,)).fetchone()
    with rejects("UNIQUE constraint"):
        operation(db, owner, "", bot, "bot.create", key=key)
    with rejects("UNIQUE constraint"):
        operation(db, owner, "", bot, "bot.pause", decision=decision)
    with rejects("fixed operation"):
        db.execute("UPDATE bot_operation SET request_digest=? WHERE bot_id=?", (_sha("changed"), bot))
    with rejects("invalid profile transition"):
        db.execute("UPDATE bot_profile SET status='paused',control_epoch=2 WHERE bot_id=?", (bot,))
    _draft(db, owner, bot, draft)
    old = _trial(db, owner, a, bot, draft)
    with rejects("invalid trial call"):
        _reserve(db, owner, a, old, _id(db))
    with rejects("not publishable"):
        _publish(db, owner, a, bot, old, draft)
    _finish(db, owner, a, old)
    _draft(db, owner, bot, draft, revision=2)
    with rejects("stale draft"):
        _draft(db, owner, bot, draft, revision=2)
    with rejects("not publishable"):
        _publish(db, owner, a, bot, old, draft)
    t = _trial(db, owner, a, bot, draft, 2)
    _finish(db, owner, a, t)
    _publish(db, owner, a, bot, t, draft, 2)
    with rejects("not publishable"):
        _publish(db, owner, a, bot, t, draft, 2, version=2)
    with rejects("fixed revision"):
        db.execute("UPDATE bot_revision SET parent_version=1 WHERE bot_id=?", (bot,))
    with rejects("stale draft"):
        _draft(db, owner, bot, draft, revision=3, base=1)
    # A new draft and a new publication must leave v1 usable in both projects.
    fresh = _id(db)
    _draft(db, owner, bot, fresh, base=1)
    updated = _trial(db, owner, a, bot, fresh)
    _finish(db, owner, a, updated)
    _publish(db, owner, a, bot, updated, fresh, version=2)
    with rejects("binding not verified"):
        _enable(db, owner, b, bot, t)
    with rejects("binding not verified"):
        _enable(db, owner, a, bot, t, at=100)
    _enable(db, owner, a, bot, t)
    _require(_binding(db, owner, a, bot) == (None, "pending", 1, 1), "pending is not live")
    with rejects("invalid binding transition"):
        db.execute("UPDATE bot_binding SET status='verified',binding_rev=1 WHERE bot_id=?", (bot,))
    with rejects("stale readback"):
        _read(db, owner, a, bot, 2)
    with rejects("stale readback"):
        _read(db, owner, a, bot, 1, digest=_sha("different"))
    read_id = _id(db)
    _read(db, owner, a, bot, 1, read_id=read_id)
    _require(_binding(db, owner, a, bot) == (1, "applied_unverified", 1, 1), "one read is insufficient")
    with rejects("UNIQUE constraint"):
        _read(db, owner, a, bot, 2, read_id=read_id)
    with rejects("stale readback"):
        _read(db, owner, a, bot, 2, digest=_sha("different"))
    _read(db, owner, a, bot, 2)
    bind(db, owner, b, bot)
    control(db, owner, a, bot, "pause")
    _require(_binding(db, owner, b, bot) == (1, "verified", 1, 1), "pause leaked across projects")
    profile_control(db, owner, bot, "pause")
    control(db, owner, a, bot, "resume")
    _require(db.execute("SELECT status FROM bot_profile WHERE bot_id=?", (bot,)).fetchone() == ("paused",),
             "binding resume changed profile")
    profile_control(db, owner, bot, "resume")
    # A new trial cannot unlock a previous grant. Rebind after revocation
    # with fresh epochs; then make a stale second read race with a pause.
    control(db, owner, a, bot, "revoke")
    with rejects("stale control"):
        control(db, owner, a, bot, "resume")
    with rejects("binding not verified"):
        _enable(db, owner, a, bot, t, expected=4, binding=2)
    rebound = _trial(db, owner, a, bot, draft, 2, expected=4)
    _finish(db, owner, a, rebound)
    _enable(db, owner, a, bot, rebound, expected=4, binding=2)
    _require(_binding(db, owner, a, bot) == (None, "pending", 5, 3), "revoked pointer revived")
    _read(db, owner, a, bot, 1)
    control(db, owner, a, bot, "pause")
    with rejects("stale readback"):
        _read(db, owner, a, bot, 2)
    with rejects("stale control"):
        control(db, owner, a, bot, "resume")
    with rejects("keep activation"):
        db.execute("DELETE FROM bot_activation WHERE bot_id=?", (bot,))
    changing = _trial(db, owner, b, bot, draft, 2, expected=1)
    _finish(db, owner, b, changing)
    _enable(db, owner, b, bot, changing, expected=1, binding=2)
    _read(db, owner, b, bot, 1, phase="failed", digest=_sha("different"))
    _require(_binding(db, owner, b, bot) == (None, "failed", 2, 2), "failed read still live")
    with rejects("stale readback"):
        _read(db, owner, b, bot, 2)
    profile_control(db, owner, bot, "archive")
    profile_control(db, owner, bot, "restore")
    for space in (a, b):
        _require(_binding(db, owner, space, bot)[1] == "revoked", "restored historical grant")
    with rejects("keep binding"):
        db.execute("DELETE FROM bot_binding WHERE bot_id=?", (bot,))


def _replacement(db, owner, space, bot, *, expected=1, change=2):
    draft = _id(db)
    _draft(db, owner, bot, draft, base=change-1)
    config = dict(dependencies=[], instructions="new instructions", actions=["read"],
                  budget=dict(max_calls=2), route=dict(channel="local"))
    trial = _trial(db, owner, space, bot, draft, expected=expected, config=config)
    _finish(db, owner, space, trial)
    _publish(db, owner, space, bot, trial, draft, version=change)
    _enable(db, owner, space, bot, trial, expected=expected, binding=change, version=change, at=40)
    return _sha(_json(config))


def _check_recovery(db, owner, space, rejects):
    bot, draft = _id(db), _id(db)
    _create(db, owner, bot)
    _draft(db, owner, bot, draft)
    initial = _trial(db, owner, space, bot, draft)
    _finish(db, owner, space, initial)
    _publish(db, owner, space, bot, initial, draft)
    _enable(db, owner, space, bot, initial)

    def read(stage, **kwargs):
        _read(db, owner, space, bot, stage, **kwargs)

    def state(rev, status, epoch=2):
        _require(_binding(db, owner, space, bot) == (rev, status, epoch, epoch),
                 f"expected revision {rev}, {status}, epoch {epoch}")

    read(1)
    with _undo(db, "first_failure"):
        read(2, phase="failed", digest=_sha("mismatch"))
        state(None, "failed", 1)
        with rejects("stale readback"):
            read(3)
        with rejects("invalid binding transition"):
            db.execute("UPDATE bot_binding SET status='verified',binding_rev=1 WHERE bot_id=?", (bot,))
    read(2)
    wrong = _replacement(db, owner, space, bot)
    state(1, "pending")
    with _undo(db, "failed_first_read"):
        read(1, phase="failed", at=41)
        state(None, "failed")
        read(3, at=43)
        state(1, "applied_unverified")
        read(4, at=44)
        state(1, "verified")
        # Future changes record the recovered pointer, never the failed change.
        _replacement(db, owner, space, bot, expected=2, change=3)
        read(1, phase="failed", at=51)
        read(3, at=52)
        read(4, at=53)
        state(1, "verified", 3)
    read(1, at=41)
    state(2, "applied_unverified")
    with rejects("stale readback"):
        read(3, at=43)
    read(2, phase="failed", digest=_sha("interrupted"), at=42)
    state(None, "failed")
    with rejects("stale readback"):
        read(4, at=44)
    with rejects("stale readback"):
        read(3, at=43, digest=wrong)
    with rejects("stale readback"):
        read(3, at=100)
    with _undo(db, "superseded"):
        _replacement(db, owner, space, bot, expected=2, change=3)
        with rejects("stale readback"):
            read(3, at=43, change=2)
        state(None, "pending", 3)
    with _undo(db, "give_up"):
        read(3, at=43, phase="failed")
        state(None, "failed")
        with rejects("stale readback"):
            read(4, at=44)

    restore_id = _id(db)
    read(3, read_id=restore_id, at=43)
    state(1, "applied_unverified")
    with rejects("UNIQUE constraint"):
        read(4, read_id=restore_id, at=44)
    with rejects("stale readback"):
        read(4, digest=wrong, at=44)
    with rejects("invalid binding transition"):
        db.execute("UPDATE bot_binding SET status='verified',binding_rev=1 WHERE bot_id=?", (bot,))
    with _undo(db, "restore_failure"):
        read(4, at=44, phase="failed", digest=wrong)
        state(None, "failed")
        with rejects("stale readback"):
            read(3, at=45)
    for action in ("pause", "revoke"):
        with _undo(db, "tightening"):
            control(db, owner, space, bot, action)
            with rejects("stale readback"):
                read(4, at=44)
            with rejects("stale control"):
                control(db, owner, space, bot, "resume")
            _require(_binding(db, owner, space, bot)[0] is None, "unverified pointer survived")
    for action, undo in (("pause", "resume"), ("archive", "restore")):
        with _undo(db, "member_changed"):
            profile_control(db, owner, bot, action)
            profile_control(db, owner, bot, undo)
            with rejects("stale readback"):
                read(4, at=44)
    with _undo(db, "project_changed"):
        db.execute("UPDATE submission_gates SET generation=generation+1 WHERE owner_id=? AND space_id=?",
                   (owner, space))
        with rejects("stale readback"):
            read(4, at=44)
        read(4, at=45, phase="failed")
        state(None, "failed")
    read(4, at=44)
    state(1, "verified")
    control(db, owner, space, bot, "pause")
    control(db, owner, space, bot, "resume")
    _require(_binding(db, owner, space, bot) == (1, "verified", 4, 2), "wrong resumed binding")


def _check_ledger(db, base, owner, a, b, session, rejects):
    bot, draft, first, second = (_id(db) for _ in range(4))
    _create(db, owner, bot)
    _draft(db, owner, bot, draft)
    trial = _trial(db, owner, a, bot, draft, channel="model")
    other = _trial(db, owner, b, bot, draft, channel="model")
    with _undo(db, "expired_project"):
        for enabled in (0, 1):
            db.execute("UPDATE submission_gates SET generation=generation+1,enabled=? WHERE owner_id=? AND space_id=?",
                       (enabled, owner, a))
            with rejects("invalid trial call"):
                _reserve(db, owner, a, trial, first)
    with _undo(db, "policy_changed"):
        db.execute("INSERT INTO task_profiles VALUES(?,?,2,?)", (owner, a, _json(dict(base.PROFILE, no_model=True))))
        with rejects("invalid trial call"):
            _reserve(db, owner, a, trial, first)
        with rejects("stale trial scope"):
            _trial(db, owner, a, bot, draft, channel="model")
    with _undo(db, "failed_trial"):
        db.execute("INSERT INTO bot_trial_result VALUES(?,?,?,?,?,?,'failed',11,'[]')",
                   (owner, a, trial, _sha("bad config"), _sha("bad positive"), _sha("denied")))
        with rejects("invalid trial call"):
            _reserve(db, owner, a, trial, first)
    with rejects("trial not verified"):
        _finish(db, owner, a, trial)
    with rejects("invalid trial call"):
        _reserve(db, owner, a, trial, first, at=100)
    # First let an ordinary (not delegated) formal claim win, then invert it.
    # The nested savepoint restores the fixture; no mocked inference row.
    with _undo(db, "formal_first"):
        base._claim(db, first, session, legacy=True, project=(owner, b))
        with rejects("bot_request_conflict"):
            _reserve(db, owner, a, trial, first)
        with rejects("bot_owner_busy"):
            _reserve(db, owner, a, trial, second)
    before = db.execute("SELECT count(*) FROM tasks").fetchone()
    _reserve(db, owner, a, trial, first)
    with rejects("bot_owner_busy"):
        _reserve(db, owner, b, other, second)
    with rejects("bot_request_conflict"):
        base._claim(db, first, session, legacy=True, project=(owner, b))
    with rejects("bot_owner_busy"):
        base._claim(db, second, session, legacy=True, project=(owner, b))
    with rejects("trial not verified"):
        _finish(db, owner, a, trial)
    _settle(db, owner, first)
    with rejects("keep trial call"):
        db.execute("DELETE FROM bot_trial_call WHERE request_id=?", (first,))
    with rejects("bot_request_conflict"):
        db.execute("INSERT OR REPLACE INTO bot_trial_call SELECT * FROM bot_trial_call WHERE request_id=?", (first,))
    with rejects("invalid trial settlement"):
        _settle(db, owner, first)
    with rejects("invalid trial settlement"):
        db.execute("""UPDATE bot_trial_call SET status='running',receipt_digest=NULL,finished_ms=NULL,
                      usage_json=NULL WHERE request_id=?""", (first,))
    with rejects("bot_request_conflict"):
        base._claim(db, first, session, legacy=True, project=(owner, b))
    _finish(db, owner, a, trial)
    _require(db.execute("SELECT count(*) FROM tasks").fetchone() == before, "trial created formal task")
    with _undo(db, "released"):
        base._claim(db, second, session, legacy=True, project=(owner, b))


def _committed_reads(db, owner, space):
    # Separate memory-only clone so that the caller's baseline stays intact.
    # This exercises committed snapshots, not the Runtime's execution adapter.
    uri = f"file:binding-{_id(db)}?mode=memory&cache=shared"

    bot, draft = _id(db), _id(db)

    def observe(status, pointer, change, target):
        with closing(sqlite3.connect(uri, uri=True, isolation_level=None)) as reader:
            reader.executescript("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN")
            row = reader.execute("""SELECT b.status,b.binding_rev,b.change_rev,v.binding_rev,t.config_json
                       FROM bot_binding b JOIN bot_activation a USING(owner_id,space_id,bot_id,change_rev)
                       JOIN bot_binding_revision v
                         ON v.owner_id=b.owner_id AND v.space_id=b.space_id AND v.bot_id=b.bot_id
                          AND v.binding_rev=CASE b.status WHEN 'pending' THEN b.change_rev
                                             WHEN 'failed' THEN a.previous_rev ELSE b.binding_rev END
                       JOIN bot_trial t USING(owner_id,space_id,bot_id,trial_id)
                       WHERE b.owner_id=? AND b.space_id=? AND b.bot_id=? AND a.stage=0""",
                                 (owner, space, bot)).fetchone()
            _require(row and row[:4] == (status, pointer, change, target), "read back wrong binding state")
            return _sha(row[4])

    @contextmanager
    def connection():
        with closing(sqlite3.connect(uri, uri=True, isolation_level=None)) as writer:
            writer.executescript("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA trusted_schema=ON")
            _isolated(writer)
            writer.create_function("ctsk9_sha256", 1, _sha, deterministic=True)
            for version in (8, 9, 10):
                writer.create_function(f"ctsk{version}_writer", 0, lambda: 1)
            yield writer

    # Keep only the in-memory database alive across the writer disconnect.
    with closing(sqlite3.connect(uri, uri=True, isolation_level=None)) as keeper:
        db.backup(keeper)
        keeper.execute("PRAGMA query_only=ON")
        _committed_switch(connection, observe, owner, space, bot, draft)


def _committed_switch(connection, observe, owner, space, bot, draft):
    with connection() as writer:
        writer.execute("BEGIN IMMEDIATE")
        _create(writer, owner, bot)
        _draft(writer, owner, bot, draft)
        trial = _trial(writer, owner, space, bot, draft)
        _finish(writer, owner, space, trial)
        _publish(writer, owner, space, bot, trial, draft)
        _enable(writer, owner, space, bot, trial)
        writer.execute("COMMIT")
        for stage, status in enumerate(("pending", "applied_unverified"), 1):
            actual = observe(status, None if stage == 1 else 1, 1, 1)
            writer.execute("BEGIN IMMEDIATE")
            _read(writer, owner, space, bot, stage, digest=actual)
            writer.execute("COMMIT")
        _require(observe("verified", 1, 1, 1) == actual, "different effective config")
        writer.execute("BEGIN IMMEDIATE")
        new_digest = _replacement(writer, owner, space, bot)
        writer.execute("COMMIT")
        applied = observe("pending", 1, 2, 2)
        _require(applied == new_digest and applied != actual, "indistinguishable versions")
        writer.execute("BEGIN IMMEDIATE")
        _read(writer, owner, space, bot, 1, at=41, digest=applied)
        writer.execute("COMMIT")

    # The first writer closed immediately after publishing the unverified
    # pointer. Only the original change can record failure and recover v1.
    with connection() as writer:
        _require(observe("applied_unverified", 2, 2, 2) == new_digest, "lost interrupted change")
        writer.execute("BEGIN IMMEDIATE")
        _read(writer, owner, space, bot, 2, at=42, phase="failed", digest=_sha("interrupted"))
        writer.execute("COMMIT")
        for stage, status in ((3, "failed"), (4, "applied_unverified")):
            restored = observe(status, None if stage == 3 else 1, 2, 1)
            _require(restored == actual, "wrong predecessor")
            writer.execute("BEGIN IMMEDIATE")
            _read(writer, owner, space, bot, stage, at=40+stage, digest=restored)
            writer.execute("COMMIT")
        _require(observe("verified", 1, 2, 1) == actual, "wrong recovered configuration")
        _require(_binding(writer, owner, space, bot) == (1, "verified", 2, 2), "epoch rewound")
        _require(writer.execute("""SELECT stage,phase,pointer FROM bot_activation
                    WHERE bot_id=? AND change_rev=2 ORDER BY stage""", (bot,)).fetchall() == [
                        (0, "pending", 1), (1, "applied_unverified", 2), (2, "failed", None),
                        (3, "applied_unverified", 1), (4, "verified", 1)], "missing recovery evidence")
        _require(not writer.execute("PRAGMA foreign_key_check").fetchall(), "orphan activation")


def verify(db):
    """Check both ownership directions and restore the synthetic baseline."""
    _isolated(db)
    base = SimpleNamespace(**runpy.run_path(str(Path(__file__).resolve().parents[2] /
                                              "v0.2.1" / "ctsk9" / "constraint_tests.py")))
    refused = 0

    @contextmanager
    def rejects(reason):
        nonlocal refused
        with _undo(db, "bad_identity"):
            try:
                yield
            except sqlite3.IntegrityError as error:
                _require(reason in str(error), f"expected {reason}, got {error}")
                refused += 1
            else:
                raise AssertionError("unexpected success: " + reason)

    owner, home = db.execute("SELECT owner_id,space_id FROM personal_home").fetchone()
    _require(not db.in_transaction, "commit probes require an idle memory clone")
    _committed_reads(db, owner, home)
    for action in ("bot.binding.enable", "assignment.request"):
        db.execute("BEGIN IMMEDIATE")
        try:
            operation(db, owner, home, seed(db, owner, home), action)
            try:
                db.execute("COMMIT")
            except sqlite3.IntegrityError as exc:
                _require(exc.sqlite_errorcode == sqlite3.SQLITE_CONSTRAINT_FOREIGNKEY, "unexpected commit error")
                refused += 1
            else:
                raise AssertionError("orphan operation committed")
        finally:
            if db.in_transaction:
                db.execute("ROLLBACK")
    with _undo(db, "identities"):
        a, b, sid = (_id(db) for _ in range(3))
        base._seed(db, project=(owner, a), sessions=(_id(db),))
        base._seed(db, project=(owner, b), sessions=(sid,))
        _check_controls(db, owner, a, b, rejects)
        _check_recovery(db, owner, a, rejects)
        _check_ledger(db, base, owner, a, b, sid, rejects)
        _require(not db.execute("PRAGMA foreign_key_check").fetchall(), "orphan effect")
    return refused
