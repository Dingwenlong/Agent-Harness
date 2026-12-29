"""Synthetic local acceptance and migration boundaries. No Runtime or model."""
from contextlib import closing, contextmanager
from hashlib import sha256
import json
import sqlite3

from migration import old, require, sandbox


def _json(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def _digest(*args):
    return sha256(_json(args).encode()).hexdigest()


def _one(db, sql, args=()):
    return db.execute(sql, args).fetchone()[0]


def _scope(owner, space):
    return dict(owner_id=owner, source_spaces=[space], source_refs=[], policy_revision=1,
                privacy_mode="local_only")


def _project(db, size):
    owner = _one(db, "SELECT owner_id FROM personal_home")
    space = _digest("synthetic-reviews", size)[:32]
    return owner, space, _digest("task_space_v1", owner, space, "session")[:32]


def _event(db, scope, event, kind, payload, task=None, *, raw_scope=None):
    owner, space, _ = scope
    db.execute("""INSERT INTO feedback_events(owner_id,space_id,event_id,task_id,event_type,
                  payload_json,privacy_mode,scope_json) VALUES(?,?,?,?,?,?,'local_only',?)""",
               (owner, space, event, task, kind, _json(payload), raw_scope or _json(_scope(owner, space))))


def _mode(db, scope, number, mode="deep_dialectic"):
    _event(db, scope, _digest(scope, "mode", number), "memory.mode", dict(sid=scope[2], mode=mode))


def _key(scope, number):
    task = _digest(scope, "review", number)[:32]
    return task, _digest(task, "decision")


def _sample(db, scope, number, outcome="accepted"):
    """Ledger fixtures model the normal pending -> evaluated transition."""
    owner, space, session = scope
    task, event = _key(scope, number)
    local = _scope(owner, space)
    resource = _digest(task, "resource")
    grant = dict(action="checklist", writer_protocol=4, space_revision=1, policy_revision=1)
    db.execute("""INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
            goal,grant_json,state,result_ref,acceptance_json,privacy_mode,scope_json)
            VALUES(?,?,?,?,?,?,'Check the date',?,'completed',?,?,'local_only',?)""",
               (*scope, task, space, task, _json(grant), resource,
                _json(dict(revision=1, scope=local, criteria=["review"])), _json(local)))
    _evaluate(db, scope, task, event, resource, outcome)


def _evaluate(db, scope, task, event, resource, outcome):
    owner, space, _ = scope
    raw = _one(db, "SELECT scope_json FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
               (owner, space, task))
    proof = _digest(task, "candidate")
    db.execute("""INSERT INTO deliverables(owner_id,space_id,task_id,deliverable_id,version,
               resource_ref,sha256,state,privacy_mode,scope_json) VALUES(?,?,?,?,1,?,?,'ready','local_only',?)""",
               (owner, space, task, task, resource, proof, raw))
    receipt = dict(review_id=event, task_id=task, acceptance_revision=1, criterion_id="review",
                   evidence_digest=proof, hash=proof, outcome=outcome, candidate_set=_digest(resource))
    _event(db, scope, event, "task.review", receipt, task, raw_scope=raw)
    evaluation = dict(task_id=task, acceptance_revision=1, evaluation_revision=1,
                      outcome=outcome, scope=json.loads(raw), evaluated_at_ms=1, evidence_digest=proof,
                      checks=[dict(criterion_id="review", evidence_ids=[event],
                                   verdict="pass" if outcome == "accepted" else "fail")])
    db.execute("""UPDATE tasks SET outcome=?,evaluation_revision=1,evaluation_json=?,revision=revision+1,
                  evidence_json=? WHERE owner_id=? AND space_id=? AND task_id=? AND outcome='pending'""",
               (outcome, _json(evaluation), _json([dict(evidence_id=event, kind="review",
                 content_hash=_digest(receipt))]), owner, space, task))
    if outcome == "accepted":
        db.execute("""INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,
                      target_ref,signal,independence_key,evidence_json,privacy_mode,scope_json)
                      VALUES(?,?,?,?,?,'verified_use',?,?,'local_only',?)""",
                   (owner, space, _digest(task, "artifact"), event, resource, task,
                    _json(dict(artifact=task, task=task, version=1, attempt=1, hash=proof, proof=proof)), raw))


def _retract(db, scope, number):
    owner, space, _ = scope
    task, event = _key(scope, number)
    _event(db, scope, _digest(task, event, "withdraw"), "task.review.retract",
           dict(task_id=task, signal="retract", retracts_event_id=event,
                acceptance_revision=1, evaluation_revision=2, outcome="inconclusive"), task)
    result = db.execute("""UPDATE tasks SET outcome='inconclusive',evaluation_revision=2,
        evaluation_json=json_set(evaluation_json,'$.outcome','inconclusive','$.evaluation_revision',2,
          '$.evaluated_at_ms',2,'$.checks',json('[{"criterion_id":"review","verdict":"unknown","evidence_ids":[]}]')),
        revision=revision+1 WHERE owner_id=? AND space_id=? AND task_id=?
        AND outcome='accepted' AND acceptance_revision=1 AND evaluation_revision=1""", (owner, space, task))
    require(result.rowcount == 1, "lost acceptance CAS")


def _observe(db, scope, number):
    db.execute("""INSERT INTO review_seen(owner_id,space_id,session_id,root_id,event_id)
                  VALUES(?,?,?,?,?)""", (*scope, *_key(scope, number)))


def seed10(db):
    """Three separate offline projects. No session, role or account grants."""
    require(_one(db, "PRAGMA user_version") == 10, "source must be CTSK 10")
    db.execute("SAVEPOINT seed_reviews")
    try:
        for size in (0, 3, 48):
            scope = _project(db, size)
            owner, space, sid = scope
            db.execute("""INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,profile_revision,
                operation_id,origin_device_id) VALUES(?,?,'local_only',?,1,?,?)""",
                       (owner, space, _json({"name": f"Review {size}"}), space, _digest("device")[:32]))
            db.execute("""INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                        VALUES(?,?,?,'local_only',?)""", (owner, space, sid, _json(_scope(owner, space))))
            _mode(db, scope, 0)
            for number in range(1, size+1):
                _sample(db, scope, number)
        require(not db.execute("PRAGMA foreign_key_check").fetchone(), "orphan pre-migration review")
    except Exception:
        db.execute("ROLLBACK TO seed_reviews")
        raise
    finally:
        db.execute("RELEASE seed_reviews")


def _initial(db):
    require(_one(db, "PRAGMA user_version") == 11, "target must be CTSK 11")
    # Read original event order independently of candidate views and compare
    # every session (not just the three isolated projects).
    modes, heads, roots = {}, {}, set()
    for row in db.execute("""SELECT owner_id,space_id,rowid,payload_json FROM feedback_events
         WHERE event_type='memory.mode' AND privacy_mode='local_only' ORDER BY rowid"""):
        owner, space, _, raw = row
        data = json.loads(raw)
        modes[owner, space, data["sid"]] = data["mode"]
    for owner, space, session, seq, event, task, raw in db.execute("""
        SELECT f.owner_id,f.space_id,t.session_id,f.rowid,f.event_id,t.root_task_id,t.budget_json
        FROM feedback_events f JOIN tasks t USING(owner_id,space_id,task_id)
        WHERE f.event_type IN ('task.review','memory.review') AND f.privacy_mode='local_only'
        AND t.root_space_id=t.space_id AND t.session_id IS NOT NULL ORDER BY f.rowid"""):
        root = (json.loads(raw or "{}").get("team") or {}).get("root") or task
        heads[owner, space, session] = seq, event
        roots.add((owner, space, session, root))
    expected = {(*scope, *heads.get(scope, (0, None)), modes.get(scope, "hybrid"))
                for scope in db.execute("SELECT owner_id,space_id,session_id FROM sessions")}
    require(set(db.execute("SELECT * FROM review_baseline")) == expected, "migration head drift")
    require(set(db.execute("SELECT * FROM review_legacy_root")) == roots, "legacy dedup set drift")
    for table in ("review_seen", "review_pair", "review_pending", "learning_decision",
                  "learning_credit", "learning_current"):
        require(not _one(db, f"SELECT count(*) FROM {table}"), f"unexpected backfill: {table}")
    for size in (0, 3, 48):
        scope = _project(db, size)
        require(modes[scope] == "deep_dialectic" and sum(r[:3] == scope for r in roots) == size,
                "missing pre-migration stream")


def _state(db, scope, seen, consumed, pending):
    for table, expected in (("review_seen", seen), ("review_pair", consumed), ("review_pending", pending)):
        actual = _one(db, f"SELECT count(*) FROM {table} WHERE owner_id=? AND space_id=? AND session_id=?", scope)
        require(actual == expected, f"unexpected {table}: {actual}, expected {expected}")


def _decision(db, scope, target, rev, *, kind="attribution", domain="project", action="learning.propose",
              draft=None, bad_result=False, key=None, binding=None):
    owner, space, sid = scope
    raw = draft or _json(dict(content="local review"))
    request, decision = _digest(target, rev, raw), _digest("confirmed", target, rev)
    result = _digest(domain, kind, target, rev, action, request, decision, raw)
    db.execute("""INSERT INTO learning_decision(owner_id,space_id,domain,session_id,registration,op_key,action,
                  kind,target,revision,expected,request_digest,decision_digest,result_digest,accepted_ms,draft_json,
                  policy_revision,bot_id,binding_rev,version)
                  VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,1,?,1,?,?,?)""",
               (owner, space, domain, sid if domain == "session" else None, _digest("registered"),
                key or _digest(target, rev)[:32], action, kind, target, rev, rev-1, request, decision,
                _digest("wrong") if bad_result else result, raw, *(binding or (None, None, None))))


def _contribution(db, scope, number, reject):
    owner, space, _ = scope
    task, event = _key(scope, number)
    subject = _digest("project", owner, space, task)
    target = _digest(owner, space, task, "task", subject, "v1")
    candidate = _digest("subject", task)
    db.execute("""INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,
                  target_ref,signal,independence_key,evidence_json,privacy_mode,scope_json)
                  VALUES(?,?,?,?,?,'learning.subject.v1',?,?,'local_only',?)""",
               (owner, space, candidate, event, _digest("task", subject, "v1"), _digest(owner, space, task),
                _json(dict(task=task, subject=subject)), _json(_scope(owner, space))))

    def credit(rev, decision="grant", **override):
        fields = dict(owner_id=owner, space_id=space, root_id=task, task_id=task, kind="task",
                      subject=subject, version="v1", rev=rev, decision=decision, target=target, revision=rev,
                      event_id=event, acceptance_revision=1, evaluation_revision=1,
                      evidence_digest=_digest(task, "candidate"), candidate=candidate)
        fields.update(override)
        db.execute(f"INSERT INTO learning_credit({','.join(fields)}) VALUES({','.join(':'+k for k in fields)})", fields)

    def active(expected):
        require(_one(db, "SELECT count(*) FROM learning_current WHERE root_id=?", (task,)) == expected,
                "wrong active contribution count")

    for override in (dict(bad_result=True), dict(draft='{"content":"ok","send":true}'),
                     dict(draft='{"content":"x","content":"y"}'), dict(draft='{"content":" "}')):
        with reject("invalid learning decision"):
            _decision(db, scope, target, 1, **override)
    with reject("unverified contribution"):
        other = _digest("unrelated session")[:32]
        db.execute("""INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                      SELECT owner_id,space_id,?,privacy_mode,scope_json FROM sessions
                      WHERE owner_id=? AND space_id=? AND session_id=?""", (other, *scope))
        _decision(db, (owner, space, other), target, 1, domain="session")
        credit(1)
    _decision(db, scope, target, 1)
    for rev, override in ((1, {}), (3, {}), (2, dict(domain="session")), (2, dict(kind="routine"))):
        with reject("invalid learning decision"):
            _decision(db, scope, target, rev, **override)
    with reject("UNIQUE constraint"):
        _decision(db, scope, target, 2, key=_digest(target, 1)[:32])
    for override in (dict(subject=_digest("wrong")), dict(version="v2"), dict(root_id=_digest("other")),
                     dict(acceptance_revision=2), dict(evaluation_revision=2),
                     dict(evidence_digest=_digest("wrong")), dict(candidate=_digest("wrong"))):
        with reject("unverified contribution"):
            credit(1, **override)
    credit(1)
    active(1)
    with reject("unverified contribution"):
        credit(1)
    with reject("unverified contribution"):
        credit(2, "oppose", revision=1)
    _decision(db, scope, target, 2)
    credit(2, "oppose")
    active(0)
    _decision(db, scope, target, 3)
    credit(3)
    active(1)
    require(_one(db, "SELECT evaluation_revision FROM tasks WHERE task_id=?", (task,)) == 1,
            "attribution edited business evaluation")
    with reject("unverified contribution"):
        _decision(db, scope, target, 4, action="learning.withdraw")
        active(0)
        credit(4)
    _retract(db, scope, number)
    active(0)
    with reject("unverified contribution"):
        _decision(db, scope, target, 4)
        credit(4)
    return task


def run(source):
    """Exercise actual COMMIT, ROLLBACK and independent reopen on private memory copies."""
    require(not source.in_transaction, "committed CTSK 11 clone required")
    _initial(source)
    cases = 0
    with sandbox() as db:
        source.backup(db)

        @contextmanager
        def reject(reason):
            nonlocal cases
            db.execute("SAVEPOINT denied_review")
            try:
                yield
            except sqlite3.IntegrityError as error:
                require(reason in str(error), f"expected {reason}, got {error}")
                cases += 1
            else:
                raise AssertionError(f"accepted {reason}")
            finally:
                db.execute("ROLLBACK TO denied_review")
                db.execute("RELEASE denied_review")

        empty, odd, full = (_project(db, n) for n in (0, 3, 48))
        with reject("sealed review baseline"):
            db.execute("INSERT INTO review_baseline SELECT * FROM review_baseline LIMIT 1")
        with reject("sealed review roots"):
            db.execute("INSERT INTO review_legacy_root SELECT * FROM review_legacy_root LIMIT 1")
        for scope, index in ((odd, 3), (full, 1), (full, 8), (full, 48)):
            with reject("old or ineligible review"):
                _observe(db, scope, index)
        db.execute("BEGIN IMMEDIATE")
        _sample(db, full, 49)
        for illegal in (-1, 0, 100):
            with reject("non-monotone review"):
                if illegal > 0:
                    _sample(db, odd, 4)
                    db.execute("INSERT INTO review_seen VALUES(200,?,?,?,?,?)", (*odd, *_key(odd, 4)))
                db.execute("INSERT INTO review_seen VALUES(?,?,?,?,?,?)", (illegal, *full, *_key(full, 49)))
        _observe(db, full, 49)
        _mode(db, full, 1)
        _state(db, full, 1, 0, 1)
        _sample(db, full, 50)
        db.commit()
        db.execute("BEGIN IMMEDIATE")
        _observe(db, full, 50)
        _state(db, full, 2, 1, 0)
        db.rollback()
        _state(db, full, 1, 0, 1)
        with sandbox() as rolled_back:
            db.backup(rolled_back)
            _state(rolled_back, full, 1, 0, 1)
        with reject("UNIQUE constraint"):
            _observe(db, full, 49)
        db.execute("BEGIN IMMEDIATE")
        _observe(db, full, 50)
        _state(db, full, 2, 1, 0)
        with reject("not an independent pair"):
            db.execute("INSERT INTO review_pair SELECT * FROM review_pair LIMIT 1")
        # A pre-existing odd tail may not pair with the first new review.
        _sample(db, odd, 4)
        _observe(db, odd, 4)
        _state(db, odd, 1, 0, 1)
        _retract(db, odd, 4)
        _state(db, odd, 1, 0, 0)
        with reject("old or ineligible review"):
            _observe(db, odd, 4)
        _sample(db, odd, 5)
        _observe(db, odd, 5)
        _mode(db, odd, 1, "hybrid")
        _state(db, odd, 2, 0, 0)
        _sample(db, odd, 6)
        _observe(db, odd, 6)
        _mode(db, odd, 2)
        _state(db, odd, 3, 0, 0)
        _sample(db, odd, 7, "rejected")
        _observe(db, odd, 7)
        _state(db, odd, 4, 0, 1)
        _sample(db, odd, 8)
        _observe(db, odd, 8)
        _state(db, odd, 5, 1, 0)
        # Cross both display limits with live observations, not only the sealed stream.
        for number in range(1, 51):
            _sample(db, empty, number, "accepted" if number % 2 else "rejected")
            _observe(db, empty, number)
            if number in (1, 2, 7, 8, 9, 10, 47, 48, 49, 50):
                _state(db, empty, number, number//2, number % 2)
        task = _contribution(db, full, 49, reject)
        _state(db, full, 2, 1, 0)
        with reject("old or ineligible review"):
            _observe(db, full, 49)
        with reject("UNIQUE constraint"):
            _observe(db, full, 50)
        for table in ("review_baseline", "review_legacy_root", "review_seen", "review_pair",
                      "learning_decision", "learning_credit"):
            with reject("immutable " + table):
                db.execute(f"UPDATE {table} SET space_id=space_id")
            with reject("immutable " + table):
                db.execute(f"DELETE FROM {table}")
        db.commit()
        # Lose the response after committing a proposal. A reader can identify
        # the exact original receipt without the writer or its approval process.
        target, = db.execute("SELECT target FROM learning_credit WHERE task_id=? AND rev=1", (task,)).fetchone()
        raw = _json(dict(content="local review"))
        request = _digest(target, 1, raw)
        decision = _digest("confirmed", target, 1)
        receipt = _digest("project", "attribution", target, 1, "learning.propose", request, decision, raw)
        scope = db.execute("SELECT owner_id,space_id FROM tasks WHERE task_id=?", (task,)).fetchone()
        identity = (*scope, _digest("registered"), "learning.propose", _digest(target, 1)[:32], request)
        sql = """SELECT target,revision,decision_digest,result_digest FROM learning_decision
                 WHERE owner_id=? AND space_id=? AND registration=? AND action=? AND op_key=? AND request_digest=?"""
        with closing(old.connect()) as reader:
            db.backup(reader)
            reader.execute("PRAGMA query_only=ON")
            before = old.facts(reader)
            for _ in range(2):
                require(reader.execute(sql, identity).fetchall() == [(target, 1, decision, receipt)],
                        "missing original receipt")
            for index in range(len(identity)):
                altered = list(identity)
                altered[index] = _digest("mismatch", index)
                require(not reader.execute(sql, altered).fetchone(), "wrong operation resolved")
                cases += 1
            require(old.facts(reader) == before, "recovery produced a write")
        with sandbox() as reopened:
            db.backup(reopened)
            _state(reopened, full, 2, 1, 0)
            _state(reopened, odd, 5, 1, 0)
            _state(reopened, empty, 50, 25, 0)
            require(not _one(reopened, "SELECT count(*) FROM learning_current"), "withdrawn credit resurrected")
            require(_one(reopened, "SELECT count(*) FROM learning_credit WHERE task_id=?", (task,)) == 3,
                    "attribution chain lost")
            require(_one(reopened, "SELECT evaluation_revision FROM tasks WHERE task_id=?", (task,)) == 2,
                    "withdrawal not committed")
            require(not reopened.execute("PRAGMA foreign_key_check").fetchone(), "orphaned review")
            require(old.facts(db) == old.facts(reopened), "reopen changed learning records")
    _initial(source)
    return cases
