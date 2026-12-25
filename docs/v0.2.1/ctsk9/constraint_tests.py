"""Offline constraints on a migrated synthetic clone; no IPC, adapters or model."""

from contextlib import contextmanager
import hashlib
import json
import sqlite3


def _sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest() if text is not None else None


def _slice(text, start, end):
    value = text.encode("utf-16-le")
    if not 0 <= start < end <= len(value) // 2:
        return None
    try:
        return value[2 * start:2 * end].decode("utf-16-le")
    except UnicodeDecodeError:
        return None


def _json(value, *, sort_keys=False):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=sort_keys)


def _id(name):
    return _sha(name)[:32]


@contextmanager
def _undo(db, name):
    db.execute(f"SAVEPOINT {name}")
    try:
        yield
    finally:
        db.execute(f"ROLLBACK TO {name}")
        db.execute(f"RELEASE {name}")


def _check(condition, message):
    if not condition:
        raise AssertionError(message)


P = (_id("fixture owner"), _id("fixture project"))
SESSIONS = tuple(map(_id, ("one", "two", "three")))
ACCOUNT = _sha("synthetic account")
RECIPIENT = _sha(_json(["chatgpt_plan", "openai.responses", ACCOUNT, 1]))
PROFILE = dict(skill=False, inspector=False, poster=False, model="off", no_model=False, required="", cases=[])
GOAL = "Review the dates"
ANSWER = "A😀B"


def _operation(db, action, key, revision, result, project=P):
    ref = _id("op:" + key)
    db.execute("""INSERT INTO history_operations(owner_id,space_id,registration_id,action,op_key,
                  op_ref,request_digest,expected_revision,result_ref) VALUES(?,?,?,?,?,?,?,?,?)""",
               (*project, _id("registration"), action, key, ref, _sha(key), revision, result))
    return ref


def _policy(db, kind, subject, revision=1, scope="project", *, read=None, epoch=1, project=P):
    # As in the writer, only a project row carries both directions. Tests
    # supply the expected revocation epoch independently of the revision.
    read = "none" if kind == "source" else (scope if read is None else read)
    future = "none" if kind == "target" else scope
    ref = _sha(_json([RECIPIENT, kind, subject, revision]))
    op = _operation(db, "policy", ref, revision - 1, ref, project)
    db.execute("""INSERT INTO history_policy(owner_id,space_id,op_ref,recipient,subject_kind,subject_id,
                revision,epoch,read_scope,future_scope,cross_session,disclosure_version)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,1)""",
               (*project, op, RECIPIENT, kind, subject, revision, epoch, read, future, "project" in (read, future)))


def _scope(project, message=None):
    return _json(dict(owner_id=project[0], privacy_mode="sync_to_platform", source_spaces=[project[1]],
                      policy_revision=1, source_refs=[dict(resource_ref=message, revision=1)] if message else []))


def _seed(db, project=P, sessions=SESSIONS, *, profile=None, read="project"):
    db.execute("""INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,profile_revision,
                operation_id,origin_device_id) VALUES(?,?,'sync_to_platform','{"name":"Review"}',1,?,?)""",
               (*project, project[1], _id("device")))
    if profile is not None:
        db.execute("INSERT INTO task_profiles VALUES(?,?,2,?)", (*project, _json(profile)))
    _policy(db, "project", project[1], read=read, project=project)
    for sid in sessions:
        db.execute("""INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                    VALUES(?,?,?,'sync_to_platform',?)""", (*project, sid, _scope(project)))
        # cloud::permit hashes (owner, space, session, profile revision, gate generation).
        permit = _sha(_json([*project, sid, 2 if profile is not None else 1, 1]))
        db.execute("INSERT INTO model_access VALUES(?,?,?,?)", (*project, sid, permit))
        _policy(db, "source", sid, project=project)
        _policy(db, "target", sid, read=read, project=project)


def _root(db, task, sid, extra, project):
    budget = dict(version="personal_text_v1", max_model_attempts=1, attempts={},
                  deadline_ms=120001, request_digest=_sha(task), **extra)
    msg = _id("message:" + task)
    db.execute("""INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
                body_json,privacy_mode,scope_json,operation_id,origin_device_id)
                VALUES(?,?,?,?,?,(SELECT count(*)+1 FROM messages WHERE owner_id=?),'human',?,
                  'sync_to_platform',?,?,?)""",
               (*project, sid, msg, task, project[0], _json({"text": GOAL}), _scope(project, msg), msg, _id("device")))
    db.execute("""INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
                submit_hash,goal,grant_json,state,acceptance_json,privacy_mode,scope_json,budget_json)
                VALUES(?,?,?,?,?,?,?,?,'{"writer_protocol":4}','blocked',
                  '{"revision":1,"scope":{},"criteria":["ok"]}','sync_to_platform',?,?)""",
               (*project, sid, task, project[1], task, _sha(task), GOAL, _scope(project, msg), _json(budget)))
    db.execute("""INSERT INTO personal_text(owner_id,space_id,session_id,task_id,message_id,
                operation_key,intent_id,projection_ref,projection_version,task_mode,purpose,
                space_revision,profile_revision,profile_digest,policy_revision)
                VALUES(?,?,?,?,?,?,?,?,1,'work','space_reasoning',1,1,?,1)""",
               (*project, sid, task, msg, task, task, task, _sha("profile")))
    db.execute("""UPDATE session_heads SET draft=json_set(draft,'$.goal',?)
                  WHERE owner_id=? AND space_id=? AND session_id=?""", (GOAL, *project, sid))


def _segment(task, ordinal=1, start=1, end=3, text="😀"):
    return [ordinal, task, "assistant", start, end, _sha(text), 1, "manual"]


def _claim(db, task, sid, segments=(), *, read="project", future="project", legacy=False,
           omit=False, count=None, digest=None, custom_scope=None, canonical=True, extra=None,
           channel="chatgpt_plan", project_epoch=1, target_epoch=1, source_epoch=1,
           recipient=RECIPIENT, infer=True, project=P):
    _root(db, task, sid, extra or {}, project)
    revision = db.execute("""SELECT generation FROM session_heads
        WHERE owner_id=? AND space_id=? AND session_id=?""", (*project, sid)).fetchone()[0]
    tail = db.execute("""SELECT position,version FROM session_turns WHERE owner_id=? AND space_id=?
        AND session_id=? ORDER BY position DESC,version DESC LIMIT 1""", (*project, sid)).fetchone() or (0, 0)
    if not (legacy or omit):
        ref = _operation(db, "send", task, revision, task, project)
        permit = db.execute("""SELECT permit FROM model_access
            WHERE owner_id=? AND space_id=? AND session_id=?""", (*project, sid)).fetchone()[0]
        db.execute("""INSERT INTO history_attempts VALUES(?,?,?,?,?,?,?,?,?,?,1,1,'fixture',?,?,?,?,?,
                      ?,?,1,?,?,?,?,?)""",
                   (*project, task, ref, sid, revision, *tail, recipient, ACCOUNT, permit, _sha("preferences"),
                    project_epoch, target_epoch, source_epoch, read, future,
                    len(segments) if count is None else count, digest or _sha(_json(segments)),
                    _sha("wire"), _sha(task), _sha("approval")))
        for segment in segments:
            db.execute("INSERT INTO history_sources VALUES(?,?,?,?,?,?,?,?,?,?,?)", (*project, task, *segment))
    if not infer:
        return
    scope = dict(owner_id=project[0], privacy_mode="local_only")
    if not legacy and future != "none":
        scope = dict(owner_id=project[0], privacy_mode="conversation_reuse_v1", space_id=project[1],
                     session_id=sid, task_id=task, request_digest=_sha(task), approval_digest=_sha("approval"))
    scope.update(custom_scope or {})
    db.execute("""INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,
                request_digest,model,scope_json,created_at_ms) VALUES(?,?,?,1,?,'fixture',?,1)""",
               (*project, task, _sha(task), _json(scope, sort_keys=canonical)))
    db.execute("""UPDATE tasks SET state='running',revision=2,budget_json=json_set(budget_json,
        '$.attempts.'||task_id,json_object('status','running','channel',?,'config_revision',1,
        'provider','openai','auth_method','chatgpt_oauth','dispatch','may_have_sent'))
        WHERE owner_id=? AND space_id=? AND task_id=?""", (channel, *project, task))


def _settle(db, task, sid, *, bind=True, answer=ANSWER, turn=ANSWER, string_scope=False):
    result = _sha(_json([task, ANSWER]))
    index = db.execute("""SELECT coalesce(max(position),0)+1 FROM session_turns
        WHERE owner_id=? AND space_id=? AND session_id=?""", (*P, sid)).fetchone()[0]
    if bind:
        db.execute("""INSERT INTO history_turns VALUES(?,?,?,?,?,1,?,?,?,?,'completed')""",
                   (*P, task, sid, index, _id("message:" + task), _sha(GOAL), _sha(ANSWER), result))
        db.execute("""INSERT INTO session_turns VALUES(?,?,?,?,1,?,?,'[]',NULL)""",
                   (*P, sid, index, GOAL, turn))
        db.execute("""UPDATE session_heads SET generation=generation+1
                      WHERE owner_id=? AND space_id=? AND session_id=?""", (*P, sid))
    db.execute("""UPDATE personal_inference SET status='completed',answer=?,finished_at_ms=2
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (answer, *P, task))
    # Like the Rust ledger, round-trip through serde_json::Value (sorted keys).
    raw = db.execute("""SELECT scope_json FROM personal_inference
        WHERE owner_id=? AND space_id=? AND task_id=?""", (*P, task)).fetchone()[0]
    evidence = _json([dict(kind="text", result_ref=result, scope=raw if string_scope else json.loads(raw))],
                     sort_keys=True)
    db.execute("""UPDATE tasks SET state='needs_review',revision=3,
        budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','completed'),
        evidence_json=?,result_ref=?
        WHERE owner_id=? AND space_id=? AND task_id=?""", (evidence, result, *P, task))


def verify_constraints(db, register=True):
    """Run the candidate against a migrated clone. Discard all test data."""
    if register:
        db.create_function("ctsk9_sha256", 1, _sha, deterministic=True)
        db.create_function("ctsk9_slice", 3, _slice, deterministic=True)
    _check(db.execute("PRAGMA foreign_keys").fetchone()[0] == 1, "foreign keys disabled")
    _check(db.execute("PRAGMA recursive_triggers").fetchone()[0] == 1, "recursive triggers disabled")
    cases = 0

    @contextmanager
    def rejects(expected):
        nonlocal cases
        with _undo(db, "negative"):
            try:
                yield
            except sqlite3.IntegrityError as exc:
                _check(expected in str(exc), f"expected {expected}, got {exc}")
                cases += 1
            else:
                raise AssertionError(f"accepted invalid write: {expected}")

    @contextmanager
    def missing_effect(table):
        # Exercise deferred constraints without attempting a COMMIT on the
        # caller's connection. The fixture remains rollback-only.
        nonlocal cases
        with _undo(db, "deferred"):
            yield
            errors = list(db.execute("PRAGMA foreign_key_check"))
            _check({r[2] for r in errors} == {table}, f"expected dangling reference to {table}")
            cases += 1

    with _undo(db, "constraints"):
        one, two, three = SESSIONS
        a, b, c = map(_id, ("a", "b", "c"))
        d, old = _id("next"), _id("old")
        # A matching digest alone grants nothing under a disabled model,
        # required output text or an invalid/null policy.
        for profile in (dict(PROFILE, no_model=True), dict(PROFILE, required="signed"),
                        dict(PROFILE, no_model=None), dict(PROFILE, required=None)):
            with rejects("history scope or manifest"):
                _seed(db, profile=profile)
                _claim(db, a, one)
        with _undo(db, "allowed_profile"):
            _seed(db, profile=PROFILE)
            _claim(db, a, one)
            _settle(db, a, one)
            _claim(db, b, two, [_segment(a)])
        with _undo(db, "publish_then_read"):
            _seed(db, read="none")
            _claim(db, a, one, read="none")
            _settle(db, a, one)
            with rejects("history preauthorization"):
                _claim(db, b, two, [_segment(a)])
            _policy(db, "project", P[1], 2)
            _policy(db, "target", two, 2)
            _claim(db, b, two, [_segment(a)])
            _settle(db, b, two)
        _seed(db)
        # Operations may not outlive their effect. No inference can upgrade
        # an old receipt or claim future reuse without a matching operation.
        with missing_effect("history_policy"):
            _operation(db, "policy", "orphan", 1, "orphan")
        with missing_effect("history_attempts"):
            _operation(db, "send", "orphan", 1, old)
        with missing_effect("personal_inference"):
            _claim(db, d, one, infer=False)
        with rejects("history scope or manifest"):
            _claim(db, d, one, omit=True)
        _claim(db, old, one, legacy=True)
        _settle(db, old, one, bind=False)
        with rejects("invalid inference settlement"):
            db.execute("""UPDATE personal_inference SET scope_json=json_set(scope_json,
                '$.privacy_mode','conversation_reuse_v1') WHERE owner_id=? AND task_id=?""", (P[0], old))
        with rejects("invalid history segment"):
            _claim(db, d, two, [_segment(old)])
        with rejects("invalid history settlement"):
            _settle(db, old, one)
        with rejects("stale history policy"):
            _policy(db, "source", one, revision=3)
        # No-op edits must not advance the epoch. A partial downgrade must
        # advance it, even if the next edit restores full access.
        for kind, subject in (("source", one), ("target", one), ("project", P[1])):
            with rejects("stale history policy"):
                _policy(db, kind, subject, 2, epoch=2)
            with rejects("stale history policy"):
                _policy(db, kind, subject, 2, "session")
            with rejects("stale history policy"):
                _policy(db, kind, subject, 2, "session", epoch=2)
                _policy(db, kind, subject, 3, epoch=3)
        for key in ("team", "project_permit", "decision_for"):
            with rejects("history preauthorization"):
                _claim(db, d, one, extra={key: _sha("not plain text")})
        with rejects("history preauthorization"):
            _claim(db, d, one, recipient=_sha("other recipient"))
        for field in ("approval_digest", "session_id", "task_id", "space_id", "request_digest", "privacy_mode"):
            with rejects("history scope or manifest"):
                _claim(db, d, one, custom_scope={field: "local_only" if field == "privacy_mode" else _sha("wrong")})
        with rejects("history scope or manifest"):
            _claim(db, d, one, canonical=False)
        with rejects("history scope or manifest"):
            _claim(db, d, one, custom_scope={"request_digest": None})
        with rejects("invalid history route"):
            _claim(db, d, one, channel=None)
        with rejects("invalid history route"):
            _claim(db, d, one, channel="api_project")

        _claim(db, a, one)
        with rejects("invalid history evidence"):
            _settle(db, a, one, string_scope=True)
        with rejects("history answer mismatch"):
            _settle(db, a, one, answer="forged")
        with rejects("history turn mismatch"):
            _settle(db, a, one, turn="forged")
        with rejects("invalid history settlement"):
            db.execute("UPDATE session_heads SET generation=generation+1 WHERE session_id=?", (one,))
            _settle(db, a, one)
        _settle(db, a, one)
        with _undo(db, "unchanged_grants"):
            _policy(db, "project", P[1], 2)
            _policy(db, "source", one, 2)
            _policy(db, "target", two, 2)
            _claim(db, b, two, [_segment(a)])
            _settle(db, b, two)
        with _undo(db, "read_revocation"):
            # Read revocations invalidate old claims but never the publication
            # of A. The project read cut and session read cut both count.
            _policy(db, "target", one, 2, "none", epoch=2)
            _policy(db, "project", P[1], 2, read="session")
            _policy(db, "project", P[1], 3)
            with rejects("history preauthorization"):
                _claim(db, b, two, [_segment(a)])
            _claim(db, b, two, [_segment(a)], target_epoch=2)
            _settle(db, b, two)
            _policy(db, "target", one, 3, epoch=2)
            with rejects("history preauthorization"):
                _claim(db, c, one, [_segment(b)], target_epoch=2)
            _claim(db, c, one, [_segment(b)], target_epoch=3)
            _settle(db, c, one)
        with _undo(db, "project_future_revocation"):
            _policy(db, "project", P[1], 2, "session", read="project", epoch=2)
            _policy(db, "project", P[1], 3, epoch=2)
            with rejects("history preauthorization"):
                _claim(db, b, two)
            with rejects("invalid history segment"):
                _claim(db, b, two, [_segment(a)], project_epoch=2)
            _claim(db, b, two, project_epoch=2)
            _settle(db, b, two)
        # A stored permit becomes stale even if a later policy still allows
        # network access or a disabled dispatch gate has since reopened.
        for change in ("profile", "gate"):
            with _undo(db, "revised_permit"):
                if change == "profile":
                    db.execute("INSERT INTO task_profiles VALUES(?,?,2,?)", (*P, _json(PROFILE)))
                else:
                    for enabled in (0, 1):
                        db.execute("""UPDATE submission_gates SET enabled=?,generation=generation+1
                                      WHERE owner_id=? AND space_id=?""", (enabled, *P))
                _check(not db.execute("""SELECT 1 FROM history_eligible
                           WHERE owner_id=? AND space_id=? AND task_id=?""", (*P, a)).fetchone(),
                       "stale network permit exposed a source")
                with rejects("history scope or manifest"):
                    _claim(db, d, one)
        with rejects("UNIQUE constraint"):
            _operation(db, "send", a, 1, d)
        with rejects("history scope or manifest"):
            _claim(db, d, two, count=1)
        for segment in (_segment(a, 2), _segment(a, text="wrong"), _segment(a, end=2),
                        _segment(a, start=2), _segment(a, end=5), _segment(d)):
            with rejects("invalid history segment"):
                _claim(db, d, two, [segment])
        with rejects("UNIQUE constraint"):
            _claim(db, d, two, [_segment(a), _segment(a, 2)])
        first, second = _segment(a), _segment(a, 2, 3, 4, "B")
        with rejects("history scope or manifest"):
            _claim(db, d, two, [first, second], digest=_sha(_json([second, first])))
        with _undo(db, "narrow"):
            _claim(db, d, two, [first, second], future="none")
            mode = db.execute("""SELECT json_extract(scope_json,'$.privacy_mode') FROM personal_inference
                               WHERE owner_id=? AND task_id=?""", (P[0], d)).fetchone()[0]
            _check(mode == "local_only", "read-only use must not grant future reuse")
            with rejects("invalid history settlement"):
                _settle(db, d, two)
            _settle(db, d, two, bind=False)
        with _undo(db, "limited"):
            _claim(db, d, one, future="session")
            _settle(db, d, one)
            # The first derivative cannot widen its own reuse, even before
            # anyone attempts to read that derivative in another session.
            with rejects("history scope or manifest"):
                _claim(db, b, one, [_segment(d)], future="project")
            _claim(db, b, one, [_segment(d)], future="session")
            _settle(db, b, one)
            with rejects("history scope or manifest"):
                _claim(db, c, one, [_segment(b)], future="project")
            with rejects("history scope or manifest"):
                _claim(db, c, three, [_segment(b)])
            with rejects("history scope or manifest"):
                _claim(db, c, three, [_segment(b)], future="none")
            _claim(db, c, one, [_segment(b)], future="none")
            _settle(db, c, one, bind=False)

        _claim(db, b, two, [_segment(a)])
        with rejects("invalid history segment"):
            db.execute("INSERT INTO history_sources VALUES(?,?,?,?,?,?,?,?,?,?,?)", (*P, b, *second))
        with rejects("invalid history settlement"):
            _policy(db, "source", one, 2, "none", epoch=2)
            _settle(db, b, two)
        with rejects("invalid history settlement"):
            _policy(db, "target", two, 2, "none", epoch=2)
            _policy(db, "target", two, 3, epoch=2)
            _settle(db, b, two)
        _settle(db, b, two)
        _claim(db, c, three, [_segment(b)])
        _settle(db, c, three)
        with _undo(db, "reachable"):
            _claim(db, d, one, [_segment(c)])
        with rejects("revoke history before archive"):
            db.execute("UPDATE session_heads SET archived=1 WHERE session_id=?", (one,))
        with rejects("revoke history before permit change"):
            db.execute("DELETE FROM model_access WHERE session_id=?", (one,))
        with _undo(db, "privacy"):
            # No-op writes and grants for an unrelated project must not
            # interfere with a downgrade once this scope has been revoked.
            _seed(db, (P[0], _id("other project")), [_id("other session")])
            session_mode = """UPDATE sessions SET privacy_mode=?1,
                scope_json=json_set(scope_json,'$.privacy_mode',?1)
                WHERE owner_id=?2 AND space_id=?3 AND session_id=?4"""
            space_mode = "UPDATE spaces SET privacy_mode=? WHERE owner_id=? AND space_id=?"
            db.execute(session_mode, ("sync_to_platform", *P, one))
            db.execute(space_mode, ("sync_to_platform", *P))
            with rejects("revoke history before session privacy change"):
                db.execute(session_mode, ("local_only", *P, one))
            with rejects("revoke history before space privacy change"):
                db.execute(space_mode, ("local_only", *P))
            _policy(db, "source", one, 2, "none", epoch=2)
            with rejects("revoke history before session privacy change"):
                db.execute(session_mode, ("local_only", *P, one))
            _policy(db, "target", one, 2, "none", epoch=2)
            _check(db.execute(session_mode, ("local_only", *P, one)).rowcount == 1,
                   "revoked session could not leave sync")
            with rejects("revoke history before space privacy change"):
                db.execute(space_mode, ("local_only", *P))
            for sid in (two, three):
                for kind in ("source", "target"):
                    _policy(db, kind, sid, 2, "none", epoch=2)
            # A project ceiling by itself still blocks a privacy downgrade.
            with rejects("revoke history before space privacy change"):
                db.execute(space_mode, ("local_only", *P))
            _policy(db, "project", P[1], 2, "none", epoch=2)
            _check(db.execute(space_mode, ("local_only", *P)).rowcount == 1,
                   "revoked project could not leave sync")
            db.execute(space_mode, ("sync_to_platform", *P))
            db.execute(session_mode, ("sync_to_platform", *P, one))
            _check(not db.execute("SELECT 1 FROM history_eligible WHERE owner_id=? AND space_id=?", P).fetchone(),
                   "returning to sync resurrected prior history")
        with rejects("bound history position"):
            db.execute("UPDATE session_turns SET response='changed' WHERE session_id=?", (one,))
        with _undo(db, "edit"):
            db.execute("""INSERT INTO session_turns VALUES(?,?,?,1,2,'edited','answer','[]',NULL)""",
                       (*P, one))
            with rejects("bound history position"):
                db.execute("DELETE FROM session_turns WHERE session_id=? AND version=2", (one,))
            with rejects("history scope or manifest"):
                _claim(db, d, two, [_segment(c)])
        for table in ("history_operations", "history_policy", "history_attempts", "history_turns", "history_sources"):
            with rejects("immutable history record"):
                db.execute(f"DELETE FROM {table} WHERE owner_id=?", (P[0],))
            with rejects("immutable history record"):
                db.execute(f"UPDATE {table} SET space_id=space_id WHERE owner_id=?", (P[0],))
        with rejects("immutable history record"):
            db.execute("""INSERT OR REPLACE INTO history_operations SELECT owner_id,space_id,registration_id,
                action,op_key,op_ref,request_digest,expected_revision,result_ref FROM history_operations
                WHERE owner_id=? AND action='send' LIMIT 1""", (P[0],))
        _policy(db, "source", one, 2, "none", epoch=2)
        _policy(db, "source", one, 3, epoch=2)
        with rejects("history scope or manifest"):
            _claim(db, d, two, [_segment(c)])
        with rejects("history preauthorization"):
            _claim(db, d, one)
        _claim(db, d, one, source_epoch=2)
        _settle(db, d, one)
        _check(not db.execute("PRAGMA foreign_key_check").fetchone(), "broken valid chain")
        _check(db.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "broken candidate integrity")
        return cases


def verify_commits(db, on_claim=None):
    """Independent commits on a fresh in-memory clone after verify_constraints.

    This *retains* the sample transactions on the clone until it is discarded.
    It must never receive a connection to a file or an attached database.
    """
    _check(not db.in_transaction, "outer transaction forbidden")
    _check(all(not r[2] and r[1] in ("main", "temp") for r in db.execute("PRAGMA database_list")),
           "in-memory clone only")
    _check(db.execute("PRAGMA foreign_keys").fetchone()[0] == 1, "foreign keys disabled")
    _check(db.execute("PRAGMA recursive_triggers").fetchone()[0] == 1, "recursive triggers disabled")
    _check(db.execute("SELECT count(*) FROM history_operations").fetchone()[0] == 0,
           "fresh clone required")
    count = 0

    @contextmanager
    def transaction(*, rejected=None, deferred=False):
        nonlocal count
        db.execute("BEGIN IMMEDIATE")
        committing = False
        try:
            yield
            committing = True
            db.execute("COMMIT")
        except sqlite3.IntegrityError as exc:
            if not rejected or rejected not in str(exc) or committing != deferred:
                raise
        else:
            _check(not rejected, f"unexpected commit: {rejected}")
        finally:
            if db.in_transaction:
                db.execute("ROLLBACK")
        count += 1

    one, two, three = SESSIONS
    other, remote = (P[0], _id("other project")), _id("other session")
    a, b, c, d, e = map(_id, ("a", "b", "c", "d", "e"))
    with transaction():
        _seed(db, read="none")
        _seed(db, other, [remote])
    with transaction(rejected="FOREIGN KEY", deferred=True):
        _operation(db, "policy", "orphan", 1, "orphan")
    with transaction(rejected="FOREIGN KEY", deferred=True):
        _claim(db, a, one, read="none", infer=False)
    with transaction():
        _claim(db, a, one, read="none")
    if on_claim:
        on_claim(db)
    with transaction(rejected="FOREIGN KEY", deferred=True):
        db.execute("""INSERT INTO history_turns VALUES(?,?,?,?,1,1,?,?,?,?,'completed')""",
                   (*P, a, one, _id("message:" + a), _sha(GOAL), _sha(ANSWER), _sha(_json([a, ANSWER]))))
    with transaction():
        _settle(db, a, one)
    # A dropped reply is resolved from the committed operation and original
    # receipt, not by issuing another claim. Verify the one reservation.
    row = db.execute("""SELECT o.result_ref,i.status,b.position,json_array_length(t.evidence_json),
                         (SELECT count(*) FROM json_each(t.budget_json,'$.attempts'))
                         FROM history_operations o JOIN history_attempts a USING(owner_id,space_id,op_ref)
                         JOIN history_turns b USING(owner_id,space_id,task_id)
                         JOIN personal_inference i USING(owner_id,space_id,task_id)
                         JOIN tasks t USING(owner_id,space_id,task_id)
                         WHERE o.owner_id=? AND o.space_id=? AND o.registration_id=?
                           AND o.action='send' AND o.op_key=? AND o.request_digest=?""",
                     (*P, _id("registration"), a, _sha(a))).fetchall()
    _check([tuple(r) for r in row] == [(a, "completed", 1, 1, 1)], "ambiguous settlement")
    with transaction(rejected="UNIQUE constraint"):
        _operation(db, "send", a, 2, d)
    # A opted in to publication only. Enabling reading afterwards must
    # preserve that opt-in, including across independently committed edits.
    with transaction():
        _policy(db, "project", P[1], 2)
        _policy(db, "target", one, 2)
    with transaction():
        _policy(db, "target", two, 2)
    with transaction():
        _policy(db, "target", three, 2)
    # A and B share a session. C uses B in a different session of the same
    # project. Identical account and owner in another project never suffice.
    with transaction():
        _claim(db, b, one, [_segment(a)])
    with transaction():
        _settle(db, b, one)
    with transaction():
        _claim(db, c, two, [_segment(b)])
    with transaction():
        _settle(db, c, two)
    with transaction(rejected="invalid history segment"):
        _claim(db, d, remote, [_segment(c)], project=other)
    with transaction():
        _policy(db, "source", one, 2, "none", epoch=2)
    with transaction():
        _policy(db, "source", one, 3, epoch=2)
    with transaction(rejected="invalid history segment"):
        _claim(db, d, three, [_segment(a)])
    with transaction(rejected="history scope or manifest"):
        _claim(db, d, three, [_segment(c)])
    with transaction():
        _claim(db, d, one, source_epoch=2)
    with transaction():
        _settle(db, d, one)
    with transaction(rejected="invalid history segment"):
        _claim(db, e, three, [_segment(d)])
    new = _segment(d)
    new[6] = 2
    with transaction():
        _claim(db, e, three, [new])
    with transaction():
        _settle(db, e, three)
    _check(not db.execute("PRAGMA foreign_key_check").fetchone(), "invalid committed binding")
    _check(db.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "invalid committed clone")
    return count
