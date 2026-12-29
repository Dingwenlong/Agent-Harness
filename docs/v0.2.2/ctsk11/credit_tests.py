"""Two members review the same local skill on independent accepted roots."""
from contextlib import contextmanager
import sqlite3

import assignment_tests as jobs
from graph_tests import _blocked, _edge
from learning_tests import _decision, _digest, _evaluate, _json, _one
from migration import old, require, sandbox


def _checked_root(db, project, session, skill):
    role = jobs._role(db, project[0])
    jobs._bind(db, project, role, [skill])
    root = jobs._prepare(db, project, session)
    task, assignment, run = root
    jobs._assign(db, project, session, root, role[0], [skill])
    jobs.old._claim(db, project, assignment)
    jobs.old._dispatch(db, run)
    db.execute("UPDATE task_units SET state='running' WHERE execution_id=?", (run,))
    item = dict(ordinal=1, digest=skill["digest"], action="check")
    result = _json(dict(methods=[item]))
    evidence = _digest(task, "checked")
    output = jobs._sha(result)
    db.execute("UPDATE task_units SET state='completed',output_hash=?,evidence=? WHERE execution_id=?",
               (output, evidence, run))
    db.execute("UPDATE tool_journal SET state='completed',result_json=?,result_hash=? WHERE execution_id=?",
               (result, output, run))
    attempt = _json(["tool", run, 0])
    use = jobs._id(db)
    proof = _digest(task, run, attempt, 1, output, evidence, jobs._sha(jobs._json([skill])), 1, _json(item))
    db.execute("INSERT INTO method_use VALUES(?,?,?,?,?,?,1,1,?,'check',?)",
               (*project, use, task, run, assignment, attempt, proof))
    resource = _digest(task, "resource")
    db.execute("""UPDATE tasks SET state='completed',result_ref=?,revision=revision+1
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (resource, *project, task))
    scope = (*project, session)
    event = _digest(task, "decision")
    _evaluate(db, scope, task, event, resource, "accepted")
    require(_one(db, "SELECT count(*) FROM learning_accepted WHERE task_id=?", (task,)) == 1,
            "missing local acceptance")
    return scope, (role[0], 1, 1), task, event, use


def _two_roots(db, domain):
    cases = 0

    @contextmanager
    def denied(reason):
        nonlocal cases
        db.execute("SAVEPOINT refused")
        try:
            yield
        except sqlite3.IntegrityError as exc:
            require(reason in str(exc), f"wrong credit rejection: {exc}")
            cases += 1
        else:
            raise AssertionError("accepted " + reason)
        finally:
            db.execute("ROLLBACK TO refused")
            db.execute("RELEASE refused")

    db.execute("BEGIN IMMEDIATE")
    project, sessions = jobs._project(db, 2)
    skill = jobs.old._skill(db, project, sessions[0])
    jobs._scope(db, project, skill)
    subject = _digest("skill", skill["id"])
    version = _json([skill["version"], skill["digest"]])
    ref = _digest("method", subject, version)
    roots = [_checked_root(db, project, sid, skill) for sid in sessions]
    require(roots[0][1] != roots[1][1] and roots[0][0] != roots[1][0], "same actor or session")
    keys = [_digest(*project, task, "method", subject, version) for _, _, task, _, _ in roots]
    children = [_digest("derived", key) for key in keys]
    db.commit()
    initial = old.facts(db)
    # A decision with an unbound target must not become a permanent CAS head.
    db.execute("BEGIN IMMEDIATE")
    _decision(db, roots[0][0], ref, 1)
    try:
        db.commit()
    except sqlite3.IntegrityError as exc:
        require(exc.sqlite_errorcode == sqlite3.SQLITE_CONSTRAINT_FOREIGNKEY, "wrong result check")
        cases += 1
        db.rollback()
    else:
        raise AssertionError("orphan attribution committed")
    require(old.facts(db) == initial, "bad proposal changed the ledger")

    def actor(i):
        return dict(domain=domain, binding=roots[i][1] if domain == "bot" else None)

    def active(reader):
        return set(reader.execute("""SELECT target,root_id FROM learning_current
                WHERE owner_id=? AND space_id=? AND kind='method' AND subject=? AND version=?""",
                                  (*project, subject, version)))

    for i, (scope, _, task, event, use) in enumerate(roots):
        db.execute("BEGIN IMMEDIATE")
        candidate = _digest("subject", task)
        sql = """INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,
                     target_ref,signal,independence_key,evidence_json,privacy_mode,scope_json)
                 SELECT owner_id,space_id,?,?,?,'learning.subject.v1',?,?,'local_only',scope_json FROM tasks
                 WHERE owner_id=? AND space_id=? AND task_id=?"""
        args = (event, ref, _digest(*project, task), _json(dict(task=task, use=use)), *project, task)
        db.execute(sql, (candidate, *args))
        with denied("UNIQUE constraint"):
            db.execute(sql, (_digest(candidate), *args))

        def credit(target, receipt):
            db.execute("""INSERT INTO learning_credit(owner_id,space_id,root_id,task_id,kind,subject,version,
                rev,decision,target,revision,event_id,acceptance_revision,evaluation_revision,evidence_digest,
                candidate,use_id) VALUES(?,?,?,?,'method',?,?,1,'grant',?,1,?,1,1,?,?,?)""",
                       (*project, task, task, subject, version, target, event,
                        _digest(task, "candidate"), candidate, receipt))

        with denied("unverified contribution"):
            _decision(db, scope, ref, 1, **actor(i))
            credit(ref, use)
        with denied("unverified contribution"):
            _decision(db, roots[1-i][0], keys[i], 1, **actor(1-i))
            credit(keys[i], use)
        _decision(db, scope, keys[i], 1, **actor(i))
        with denied("unverified contribution"):
            credit(keys[i], roots[1-i][-1])
        credit(keys[i], use)
        _edge(db, scope, children[i], keys[i])
        _decision(db, scope, children[i], 1, kind="method", **actor(i))
        db.commit()
        require(active(db) == {(keys[j], roots[j][2]) for j in range(i+1)}
                and not _blocked(db, scope), "a peer contribution invalidated an independent root")

    db.execute("BEGIN IMMEDIATE")
    _decision(db, roots[1][0], keys[1], 2, action="learning.withdraw", **actor(1))
    db.commit()
    with sandbox() as reader:
        db.backup(reader)
        require(active(reader) == {(keys[0], roots[0][2])}, "withdrawal crossed roots")
        require(_blocked(reader, roots[0][0]) == {(keys[1], 1), (keys[1], 2), (children[1], 1)},
                "incorrect downstream invalidation")
        require(reader.execute("""SELECT count(*),count(DISTINCT independence_key) FROM evidence_candidates
                   WHERE target_ref=? AND signal='learning.subject.v1'""", (ref,)).fetchone() == (2, 2),
                "object grouping lost")
        require(old.facts(reader) == old.facts(db), "reopen drift")
    return cases


def run(source):
    cases = 0
    for domain in ("bot", "session"):
        with sandbox() as db:
            source.backup(db)
            cases += _two_roots(db, domain)
    return cases
