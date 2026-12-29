"""CTSK 11 history probes. Caller owns a disposable in-memory clone."""
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
import json
import runpy
import sqlite3
from migration import old as ledger

base = SimpleNamespace(**runpy.run_path(str(Path(__file__).resolve().parents[2]
                                           / "v0.2.1/ctsk9/constraint_tests.py")))
sha, dump, check, undo = base._sha, base._json, base._check, base._undo
recipient = base.RECIPIENT


def id_for(name):
    return base._id("ctsk11-" + name)


def _one(db, sql, args=()):
    return db.execute(sql, args).fetchone()[0]


def _correct(db, project, original, replacement, *, previous=0, decision="replace",
             scope=("sync_to_platform", "reference", recipient), corrupt=False):
    registration = id_for("registration")
    key = sha(dump([original, replacement, previous, decision]))
    signed = [*project, *scope, original, replacement, previous, decision, registration, key]
    digest = sha(dump(["ctsk11.correction", *signed]))
    db.execute("""INSERT INTO history_corrections VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)""",
               (*project, *scope, original, replacement, previous+1, previous, decision,
                registration, key, sha("bad") if corrupt else digest))


def _dispatch(db, project, task):
    db.execute("""UPDATE tasks SET state='running',revision=2,budget_json=json_set(budget_json,
        '$.attempts.'||task_id,json_object('status','running','channel','chatgpt_plan','config_revision',1,
        'provider','openai','auth_method','chatgpt_oauth','dispatch','may_have_sent'))
        WHERE owner_id=? AND space_id=? AND task_id=?""", (*project, task))


def _claim(db, project, task, sid, segments=(), *, future="project", defect="", stop=""):
    # Build independent canonical digests before writing a single source.
    items = []
    for segment in segments:
        row = db.execute("""SELECT chain FROM history_choice
            WHERE owner_id=? AND space_id=? AND task_id=? AND role=?""",
            (*project, segment[1], segment[2])).fetchone()
        items.append([*segment, json.loads(row[0]) if row else None])
    wire = sha("wire")
    manifest = sha(dump(segments))
    proof = sha(dump(["ctsk11.proof", items])) if defect != "digest" else sha("wrong")
    request_base, approval_base = sha(task), sha("approval")
    request = sha(dump(["ctsk11.request", request_base, *project, sid, recipient, "project",
                        future, manifest, wire, len(items), proof]))
    if defect == "downgrade":
        request = request_base
    approval = sha(dump(["ctsk11.approval", approval_base, request, proof]))
    if defect == "approval":
        approval = approval_base
    # The frozen helper's root embeds sha(task) as the v1 request digest.
    # Seed equivalent rows with the actual v11 request instead.
    msg = base._id("message:" + task)
    budget = dict(version="personal_text_v1", max_model_attempts=1, attempts={},
                  deadline_ms=120001, request_digest=request)
    db.execute("""INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
                body_json,privacy_mode,scope_json,operation_id,origin_device_id)
                VALUES(?,?,?,?,?,(SELECT count(*)+1 FROM messages WHERE owner_id=?),'human',?,
                  'sync_to_platform',?,?,?)""",
               (*project, sid, msg, task, project[0], dump({"text": base.GOAL}),
                base._scope(project, msg), msg, id_for("device")))
    db.execute("""INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
                submit_hash,goal,grant_json,state,acceptance_json,privacy_mode,scope_json,budget_json)
                VALUES(?,?,?,?,?,?,?,?,'{"writer_protocol":4}','blocked',
                  '{"revision":1,"scope":{},"criteria":["ok"]}','sync_to_platform',?,?)""",
               (*project, sid, task, project[1], task, sha(task), base.GOAL, base._scope(project, msg), dump(budget)))
    db.execute("""INSERT INTO personal_text(owner_id,space_id,session_id,task_id,message_id,
                operation_key,intent_id,projection_ref,projection_version,task_mode,purpose,
                space_revision,profile_revision,profile_digest,policy_revision)
                VALUES(?,?,?,?,?,?,?,?,1,'work','space_reasoning',1,1,?,1)""",
               (*project, sid, task, msg, task, task, task, sha("profile")))
    revision, = db.execute("""UPDATE session_heads SET draft=json_set(draft,'$.goal',?)
        WHERE owner_id=? AND space_id=? AND session_id=? RETURNING generation""",
        (base.GOAL, *project, sid)).fetchone()
    tail = db.execute("""SELECT position,version FROM session_turns WHERE owner_id=? AND space_id=?
        AND session_id=? ORDER BY position DESC,version DESC LIMIT 1""", (*project, sid)).fetchone() or (0, 0)
    ref = id_for("op:" + task)
    db.execute("""INSERT INTO history_operations VALUES(?,?,?,'send',?,?,?,?,?)""",
               (*project, id_for("registration"), task, ref, request, revision, task))
    permit = _one(db, "SELECT permit FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
                  (*project, sid))
    db.execute("""INSERT INTO history_attempts VALUES(?,?,?,?,?,?,?,?,?,?,1,1,'fixture',?,?,1,1,1,
                  'project',?,1,?,?,?,?,?)""",
               (*project, task, ref, sid, revision, *tail, recipient, base.ACCOUNT, permit, sha("preferences"),
                future, len(segments), manifest, wire, request, approval))
    for segment in segments:
        db.execute("INSERT INTO history_sources VALUES(?,?,?,?,?,?,?,?,?,?,?)", (*project, task, *segment))
    if stop == "attempt":
        return
    if defect != "omit":
        db.execute("INSERT INTO history_proof VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                   (*project, task, ref, request, recipient, "project", future, manifest,
                    sha("other wire") if defect == "wire" else wire, len(items), proof, request_base, approval_base))
        for index, item in enumerate(items):
            if defect == "partial" and index == 0:
                continue
            if defect == "head":
                item[-1][1] += 1
            if defect == "order":
                item = items[-1-index]
            db.execute("INSERT INTO history_proof_items VALUES(?,?,?,?,?)", (*project, task, index+1, dump(item)))
    if stop == "proof":
        return
    scope = dict(owner_id=project[0], privacy_mode="local_only")
    if future != "none":
        scope = dict(owner_id=project[0], privacy_mode="conversation_reuse_v1", space_id=project[1],
                     session_id=sid, task_id=task, request_digest=request, approval_digest=approval)
    db.execute("""INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,
                request_digest,model,scope_json,created_at_ms) VALUES(?,?,?,1,?,'fixture',?,1)""",
               (*project, task, request, dump(scope, sort_keys=True)))
    if stop != "inference":
        _dispatch(db, project, task)


def _settle(db, project, task, sid, bind=True):
    result = sha(dump([task, base.ANSWER]))
    index = _one(db, """SELECT coalesce(max(position),0)+1 FROM session_turns
        WHERE owner_id=? AND space_id=? AND session_id=?""", (*project, sid))
    if bind:
        db.execute("""INSERT INTO history_turns VALUES(?,?,?,?,?,1,?,?,?,?,'completed')""",
                   (*project, task, sid, index, base._id("message:" + task), sha(base.GOAL), sha(base.ANSWER), result))
    db.execute("INSERT INTO session_turns VALUES(?,?,?,?,1,?,?,'[]',NULL)",
               (*project, sid, index, base.GOAL, base.ANSWER))
    db.execute("""UPDATE session_heads SET generation=generation+1
                  WHERE owner_id=? AND space_id=? AND session_id=?""", (*project, sid))
    raw, = db.execute("""UPDATE personal_inference SET status='completed',answer=?,finished_at_ms=2
                  WHERE owner_id=? AND space_id=? AND task_id=? RETURNING scope_json""",
                  (base.ANSWER, *project, task)).fetchone()
    evidence = dump([dict(kind="text", result_ref=result, scope=json.loads(raw))], sort_keys=True)
    db.execute("""UPDATE tasks SET state='needs_review',revision=3,
        budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','completed'),
        evidence_json=?,result_ref=? WHERE owner_id=? AND space_id=? AND task_id=?""",
        (evidence, result, *project, task))


def run(db):
    """All writes, including successful completions, are rollback-only."""
    count = 0

    @contextmanager
    def reject(reason):
        nonlocal count
        with undo(db, "bad_history"):
            try:
                yield
            except sqlite3.IntegrityError as error:
                check(reason in str(error), f"expected {reason}, got {error}")
                count += 1
            else:
                raise AssertionError("accepted " + reason)

    owner = _one(db, "SELECT owner_id FROM personal_home")
    project = owner, id_for("project")
    first, second, third, local = map(id_for, ("first", "second", "third", "local"))
    a, b, c, d, e = map(id_for, "abcde")
    local_domain = ("local_only", "lookup", "")

    def anchor(task, role="assistant"):
        return _one(db, "SELECT anchor FROM history_cloud_anchor WHERE task_id=? AND role=?", (task, role))

    def eligible(task, role="assistant"):
        return bool(_one(db, "SELECT count(*) FROM history_eligible WHERE task_id=? AND role=?", (task, role)))

    def pair(task):
        return [[ordinal, task, role, 0, len(text.encode("utf-16-le"))//2, sha(text), 1, "manual"]
                for ordinal, (role, text) in enumerate((("user", base.GOAL), ("assistant", base.ANSWER)), 1)]

    def complete(task):
        return eligible(task, "user") and eligible(task, "assistant")

    check([row[2] for row in db.execute("PRAGMA index_info(history_replaced_by)")] ==
          ["owner_id", "space_id", "residence", "purpose", "recipient", "replacement"],
          "reverse lookup lacks a scope key")

    # A released inner savepoint is not a COMMIT. Try to persist the broken
    # proof at the transaction boundary and check rollback of the whole bill.
    initial = ledger.facts(db)
    for stop, missing in (("attempt", {"personal_inference", "history_proof"}), ("proof", {"personal_inference"})):
        db.execute("BEGIN IMMEDIATE")
        try:
            base._seed(db, project, (first, second, third))
            _claim(db, project, a, first, stop=stop)
            check({r[2] for r in db.execute("PRAGMA foreign_key_check")} == missing, "wrong deferred check")
            try:
                db.commit()
            except sqlite3.IntegrityError as error:
                check(error.sqlite_errorcode == sqlite3.SQLITE_CONSTRAINT_FOREIGNKEY, "unrelated failure")
                count += 1
            else:
                raise AssertionError("incomplete attempt committed")
        finally:
            db.rollback()
        check(ledger.facts(db) == initial, "failed claim changed history or billing")

    with undo(db, "history11"):
        with reject("sealed history"):
            db.execute("INSERT INTO history_legacy VALUES('o','s','t','r','d')")
        old = db.execute("SELECT * FROM history_legacy LIMIT 1").fetchone()
        if old:
            with reject("sealed history"):
                db.execute("UPDATE history_legacy SET op_ref=op_ref")
            with reject("sealed history"):
                db.execute("DELETE FROM history_legacy")
            with reject("invalid history obligation"):
                db.execute("INSERT INTO history_obligation VALUES(?,?,?,?,?)", old)
        # No account, no history policy, two genuine local requests.
        db.execute("""INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,profile_revision,
                    operation_id,origin_device_id) VALUES(?,?,'local_only','{"name":"Local"}',1,?,?)""",
                   (owner, local, local, id_for("device")))
        db.execute("""INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                    VALUES(?,?,?,'local_only',?)""",
                   (owner, local, local, dump(dict(owner_id=owner, privacy_mode="local_only",
                                                  source_spaces=[local], source_refs=[], policy_revision=1))))
        for pos in range(1, 19):
            db.execute("INSERT INTO session_turns VALUES(?,?,?,?,1,?,'已停止生成。','[]',NULL)",
                       (owner, local, local, pos, f"version {pos}"))
        anchors = [_one(db, "SELECT anchor FROM history_local_anchor WHERE session_id=? AND json_extract(anchor,'$[1]')=?",
                        (local, pos)) for pos in range(1, 19)]

        def correct_local(src, dst, **kw):
            _correct(db, (owner, local), src, dst, scope=local_domain, **kw)

        with undo(db, "independent_local"):
            correct_local(anchors[0], anchors[1])
            check(db.execute("""SELECT residence,purpose,recipient FROM history_paths
                  WHERE owner_id=? AND space_id=? AND original=? AND replacement=?""",
                  (owner, local, *anchors[:2])).fetchall() == [local_domain], "lost local correction scope")
            correct_local(anchors[0], anchors[1], previous=1, decision="withdraw")
            choices = {row[0] for row in db.execute("SELECT anchor FROM history_local_choice WHERE session_id=?",
                                                    (local,))}
            check(choices == set(anchors[1:]), "local withdrawal lost independent request or revived original")
            with reject("unverified correction path"):
                correct_local(anchors[2], anchors[0])
            correct_local(anchors[2], anchors[1])

        with reject("unverified correction"):
            correct_local(anchors[0], anchors[1], corrupt=True)
        with reject("unverified correction"):
            correct_local(anchors[0], anchors[1].replace("goal", "response"))
        with reject("unverified correction"):
            correct_local(anchors[0], anchors[1], previous=1)
        with reject("replacement<>original"):
            correct_local(anchors[0], anchors[0])
        with reject("unverified correction"):
            db.execute("INSERT INTO session_turns VALUES(?,?,?,1,2,'new version','pending','[]',NULL)",
                       (owner, local, local))
            correct_local(anchors[0], anchors[1])
        with reject("unverified correction"):
            db.execute("INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json) "
                       "SELECT owner_id,space_id,?,'local_only',scope_json FROM sessions WHERE session_id=?",
                       (first, local))
            db.execute("INSERT INTO session_turns VALUES(?,?,?,1,1,'other session','pending','[]',NULL)",
                       (owner, local, first))
            correct_local(anchors[0], _one(db, "SELECT anchor FROM history_local_anchor WHERE session_id=?", (first,)))
        with reject("unverified correction path"):
            correct_local(anchors[0], anchors[1])
            db.execute("INSERT INTO session_turns VALUES(?,?,?,1,2,'new version','pending','[]',NULL)",
                       (owner, local, local))
            correct_local(anchors[1], anchors[2])
        for left, right in zip(anchors[:16], anchors[1:]):
            correct_local(left, right)
        check(set(db.execute("SELECT anchor FROM history_local_choice WHERE session_id=?", (local,))) ==
              {(anchors[16],), (anchors[17],)}, "local correction chain")
        with reject("invalid correction graph"):
            correct_local(anchors[16], anchors[17])
        with reject("invalid correction graph"):
            correct_local(anchors[16], anchors[0])
        with reject("immutable correction"):
            db.execute("DELETE FROM history_corrections")
        with reject("immutable correction"):
            db.execute("UPDATE history_corrections SET decision='withdraw'")
        check(not _one(db, "SELECT count(*) FROM history_attempts WHERE space_id=?", (local,)), "local became cloud")
        check(not _one(db, "SELECT count(*) FROM history_turns WHERE space_id=?", (local,)), "local created history")
        base._seed(db, project, (first, second, third))
        for defect, reason in (("omit", "history scope"), ("digest", "history scope"),
                               ("downgrade", "invalid history proof"), ("approval", "invalid history proof"),
                               ("wire", "invalid history proof")):
            with reject(reason):
                _claim(db, project, a, first, defect=defect)
        _claim(db, project, a, first)
        _settle(db, project, a, first)
        original = anchor(a)
        check(complete(a), "zero-source proof lost")
        # B is independent. Withdraw only A's correction, keeping B open for
        # a fresh selection. Neither the old zero-head consumer nor a consumer
        # of the active replacement can inherit B's current proof.
        for role, other in (("assistant", "user"), ("user", "assistant")):
            with undo(db, "independent_cloud"):
                _claim(db, project, b, second)
                _settle(db, project, b, second)
                _claim(db, project, c, third, pair(b))
                _settle(db, project, c, third)
                check(complete(c), "original pair unusable")
                src, dst = anchor(a, role), anchor(b, role)
                _correct(db, project, src, dst)
                check(db.execute("""SELECT residence,purpose,recipient FROM history_paths
                      WHERE owner_id=? AND space_id=? AND original=? AND replacement=?""",
                      (*project, src, dst)).fetchall() == [("sync_to_platform", "reference", recipient)],
                      "lost cloud correction scope")
                check(not eligible(a, role) and eligible(a, other) and complete(b) and not eligible(c),
                      "cloud correction changed the other role or kept an old proof")
                _claim(db, project, e, third, pair(b))
                _settle(db, project, e, third)
                check(complete(e), "corrected pair unusable")
                _correct(db, project, src, dst, previous=1, decision="withdraw")
                check(not eligible(a, role) and eligible(a, other) and complete(b),
                      "withdrawal lost independent answer or revived original")
                check(not eligible(c) and not eligible(e) and eligible(c, "user") and eligible(e, "user"),
                      "old decision chain was silently reused")
                with reject("invalid history segment"):
                    _claim(db, project, d, third, pair(a))
                with reject("invalid history segment"):
                    _claim(db, project, d, third, pair(e))
                _claim(db, project, d, third, pair(b))
                _settle(db, project, d, third)
                check(complete(d), "independent replacement cannot be selected again")
        parts = [base._segment(a), base._segment(a, ordinal=2, start=0, end=1, text="A")]
        for defect, reason in (("partial", "history scope"), ("order", "invalid history item"),
                               ("head", "invalid history item"), ("omit", "history scope")):
            with reject(reason):
                _claim(db, project, b, second, parts, defect=defect)
        _claim(db, project, b, second, parts)
        _settle(db, project, b, second)
        revised = anchor(b)
        with reject("unverified correction"):
            _correct(db, project, anchors[0], revised)
        with reject("unverified correction"):
            _correct(db, project, original, revised, scope=local_domain)
        with reject("unverified correction"):
            _correct(db, project, original, revised, scope=("sync_to_platform", "reference", sha("other")))
        with reject("unverified correction"):
            _correct(db, project, original, revised, scope=("sync_to_platform", "lookup", recipient))
        with reject("unverified correction"):
            _correct(db, project, original.replace(sha(base.ANSWER), sha("forged")), revised)
        with reject("unverified correction"):
            base._policy(db, "source", first, 2, "none", epoch=2, project=project)
            _correct(db, project, original, revised)
        for table, suffix in (("history_proof", "proof"), ("history_proof_items", "item"),
                              ("history_obligation", "obligation")):
            with reject("immutable history " + suffix):
                db.execute(f"DELETE FROM {table}")
            with reject("immutable history " + suffix):
                db.execute(f"UPDATE {table} SET space_id=space_id")
        with reject("invalid history item"):
            db.execute("INSERT INTO history_proof_items SELECT * FROM history_proof_items LIMIT 1")
        with reject("invalid history proof"):
            db.execute("INSERT INTO history_proof SELECT * FROM history_proof LIMIT 1")

        def correct():
            _correct(db, project, original, revised)

        with reject("stale dispatch proof"):
            _claim(db, project, c, third, parts, stop="inference")
            correct()
            _dispatch(db, project, c)
        with reject("stale dispatch proof"):
            _claim(db, project, c, third, parts, stop="inference")
            db.execute("UPDATE session_heads SET generation=generation+1 WHERE session_id=?", (third,))
            _dispatch(db, project, c)
        with reject("invalid history settlement"):
            _claim(db, project, c, third, parts)
            correct()
            _settle(db, project, c, third)
        with reject("stale completion proof"):
            _claim(db, project, c, third, parts, future="none")
            correct()
            _settle(db, project, c, third, bind=False)
        with undo(db, "no_future"):
            _claim(db, project, c, third, parts, future="none")
            _settle(db, project, c, third, bind=False)
            check(not eligible(c), "future=none entered history")
        _claim(db, project, c, third, parts)
        _settle(db, project, c, third)
        _claim(db, project, d, third, [base._segment(c)])
        _settle(db, project, d, third)
        check(eligible(b) and eligible(c) and eligible(d), "valid upstream rejected")
        correct()
        check(not eligible(a) and eligible(a, "user") and complete(b), "correction exception or role failed")
        check(not eligible(c) and not eligible(d), "stale conclusion reused downstream")
        check(eligible(c, "user") and eligible(d, "user"), "stale answer also suppressed its prompt")
        with undo(db, "independent_prompt"):
            # C's original request is unaffected by its superseded answer.
            # E uses that request only. Revocation of A still closes BOTH roles.
            _claim(db, project, e, third, pair(c)[:1])
            _settle(db, project, e, third)
            check(complete(e), "correction traversal crossed a user message")
            base._policy(db, "source", first, 2, "none", epoch=2, project=project)
            check(not any(eligible(task, role) for task in (b, c, d, e) for role in ("user", "assistant")),
                  "a user message bypassed full upstream authorization")
        with reject("unverified correction"):
            correct()
        with reject("invalid history segment"):
            _claim(db, project, e, third, parts)
        with undo(db, "source_revoked"):
            base._policy(db, "source", first, 2, "none", epoch=2, project=project)
            check(not eligible(b) and not eligible(b, "user"), "correction granted source authority")
            with reject("invalid history segment"):
                _claim(db, project, e, third, [base._segment(b)])
            with reject("invalid history segment"):
                _claim(db, project, e, third, pair(b)[:1])
        _claim(db, project, e, third, pair(b))
        _settle(db, project, e, third)
        check(eligible(e), "explicitly reviewed replacement unusable")
        _correct(db, project, original, revised, previous=1, decision="withdraw")
        check(not any(eligible(task) for task in (a, b, c, d, e)), "withdrawal revived old selection")
        check(all(eligible(task, "user") for task in (a, b, c, d, e)), "withdrawal lost independent prompts")
        for task in (a, b, e):
            with reject("invalid history segment"):
                _claim(db, project, id_for("blocked pair"), third, pair(task))
        _correct(db, project, original, revised, previous=2)
        check(complete(b) and not eligible(e), "proof silently rebound to a later decision")
        check(not db.execute("PRAGMA foreign_key_check").fetchall(), "dangling history relation")
    return count
