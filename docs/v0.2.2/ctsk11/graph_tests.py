"""Rollback-only tests for the CTSK 11 learning dependency graph."""
from contextlib import contextmanager
import sqlite3

from learning_tests import _decision, _digest, _json, _key, _one, _project, _retract, _sample, _scope
from migration import require, sandbox


def _edge(db, scope, consumer, source, ordinal=1, *, rev=1, source_rev=1,
          digest=None, epoch=1, purpose="derive"):
    project = scope[:2]
    if digest is None:
        digest = _one(db, """SELECT result_digest FROM learning_decision
            WHERE owner_id=? AND space_id=? AND target=? AND revision=?""",
                      (*project, source, source_rev))
    db.execute("INSERT INTO learning_input VALUES(?,?,?,?,?,?,?,?,?,?)",
               (*project, consumer, rev, ordinal, source, source_rev, purpose, digest, epoch))


def _node(db, scope, key, parents=(), *, domain="project", rev=1):
    for ordinal, source in enumerate(parents, 1):
        _edge(db, scope, key, source, ordinal, rev=rev)
    _decision(db, scope, key, rev, domain=domain, kind="method")
    return key


def _attribution(db, scope, number):
    """An actual accepted local source, not a draft with a fabricated credit."""
    _sample(db, scope, number)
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
    _decision(db, scope, target, 1)
    db.execute("""INSERT INTO learning_credit(owner_id,space_id,root_id,task_id,kind,subject,version,
        rev,decision,target,revision,event_id,acceptance_revision,evaluation_revision,evidence_digest,candidate)
        VALUES(?,?,?,?,'task',?,'v1',1,'grant',?,1,?,1,1,?,?)""",
               (owner, space, task, task, subject, target, event, _digest(task, "candidate"), candidate))
    require(_one(db, "SELECT count(*) FROM learning_current WHERE target=?", (target,)) == 1,
            "missing source credit")
    return target


def _blocked(db, scope):
    rows = db.execute("SELECT target,revision FROM learning_blocked WHERE owner_id=? AND space_id=?",
                      scope[:2]).fetchall()
    require(len(rows) == len(set(rows)), "shared ancestor counted more than once")
    return set(rows)


def _width_limit(db, scope, reject):
    # Each branch is individually legal. Combined, 223 leaves + 28 groups +
    # four branches + the consumer reach the exact 256-node ceiling.
    leaves = [_node(db, scope, _digest("leaf", i)) for i in range(224)]
    groups = [_node(db, scope, _digest("group", i), leaves[i:i+8]) for i in range(0, 224, 8)]
    branches = [_node(db, scope, _digest("branch", i), groups[i:i+7]) for i in range(0, 28, 7)]
    with reject("dependency scope or graph limit"):
        _node(db, scope, _digest("257 nodes"), branches)
    partial = _node(db, scope, _digest("partial group"), leaves[-8:-1])
    final = _node(db, scope, _digest("partial branch"), [*groups[-7:-1], partial])
    _node(db, scope, _digest("256 nodes"), [*branches[:-1], final])
    with reject("ordinal BETWEEN"):
        _node(db, scope, _digest("nine sources"), leaves[:9])


def run(source):
    require(not source.in_transaction and _one(source, "PRAGMA user_version") == 11,
            "expected a committed synthetic candidate")
    cases = 0
    with sandbox() as db:
        source.backup(db)
        scope, elsewhere = _project(db, 0), _project(db, 3)
        owner, space, sid = scope

        @contextmanager
        def reject(reason):
            nonlocal cases
            db.execute("SAVEPOINT bad_graph")
            try:
                yield
            except sqlite3.IntegrityError as error:
                require(reason in str(error), f"expected {reason}, got {error}")
                cases += 1
            else:
                raise AssertionError("admitted " + reason)
            finally:
                db.execute("ROLLBACK TO bad_graph")
                db.execute("RELEASE bad_graph")

        db.execute("BEGIN IMMEDIATE")
        origin = _attribution(db, scope, 1)
        independent = _node(db, scope, _digest("independent"))
        first = _node(db, scope, _digest("first"), [origin])
        second = _node(db, scope, _digest("second"), [origin, independent])
        joined = _node(db, scope, _digest("joined"), [first, second])
        final = _node(db, scope, _digest("downstream"), [joined])
        require(not _blocked(db, scope), "valid diamond blocked")
        db.commit()

        # Consumer is deferred; an orphan must not survive COMMIT.
        db.execute("BEGIN IMMEDIATE")
        unbound = _digest("orphan")
        _edge(db, scope, unbound, origin)
        try:
            db.commit()
        except sqlite3.IntegrityError as error:
            require(error.sqlite_errorcode == sqlite3.SQLITE_CONSTRAINT_FOREIGNKEY, "wrong deferred error")
            cases += 1
            db.rollback()
        else:
            raise AssertionError("committed an orphan edge")
        require(not _one(db, "SELECT count(*) FROM learning_input WHERE target=?", (unbound,)),
                "rollback retained an orphan")

        db.execute("BEGIN IMMEDIATE")
        digest = _one(db, "SELECT result_digest FROM learning_decision WHERE target=?", (origin,))
        for options in (dict(digest=_digest("forged")), dict(epoch=2), dict(ordinal=2),
                        dict(source_rev=2, digest=digest)):
            with reject("unverified dependency"):
                _edge(db, scope, unbound, origin, **options)
        with reject("unverified dependency"):
            _edge(db, elsewhere, unbound, origin, digest=digest)
        with reject("unverified dependency"):
            _edge(db, scope, unbound, _digest("absent"), digest=digest)
        with reject("purpose IN"):
            _edge(db, scope, unbound, origin, purpose="execute")
        with reject("UNIQUE constraint"):
            _node(db, scope, unbound, [origin, origin])
        with reject("immutable learning_input"):
            db.execute("UPDATE learning_input SET permission_epoch=2")
        with reject("immutable learning_input"):
            db.execute("DELETE FROM learning_input")
        # No self-edge even across revisions. No two deferred endpoints.
        # Closing the diamond back onto the old consumer is also forbidden.
        with reject("source<>target"):
            _edge(db, scope, first, first, rev=2)
        with reject("unverified dependency"):
            _decision(db, scope, unbound, 1)
            _edge(db, scope, _digest("other consumer"), unbound)
        with reject("unverified dependency"):
            _edge(db, scope, origin, final)
        with reject("dependency scope or graph limit"):
            _node(db, scope, first, [final], rev=2)
        # An admitted edge is not an authorization to finalize. Recheck
        # changes between staging and decision within the same transaction.
        with reject("dependency scope or graph limit"):
            _edge(db, scope, unbound, first)
            _node(db, scope, first, [origin], rev=2)
            _decision(db, scope, unbound, 1, kind="method")
        with reject("dependency scope or graph limit"):
            _edge(db, scope, unbound, final)
            _retract(db, scope, 1)
            _decision(db, scope, unbound, 1, kind="method")
        with reject("dependency scope or graph limit"):
            _node(db, scope, unbound, [origin], domain="session")
        local = _node(db, scope, _digest("session"), domain="session")
        with reject("dependency scope or graph limit"):
            other = _digest("unrelated")[:32]
            db.execute("""INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                       SELECT owner_id,space_id,?,privacy_mode,scope_json FROM sessions
                       WHERE owner_id=? AND space_id=? AND session_id=?""", (other, owner, space, sid))
            _node(db, (owner, space, other), unbound, [local], domain="session")
        parent = independent
        for n in range(16):
            parent = _node(db, scope, _digest("level", n), [parent])
        with reject("dependency scope or graph limit"):
            _node(db, scope, unbound, [parent])
        _width_limit(db, scope, reject)
        require(not _blocked(db, scope), "unrelated sources marked lost")
        with reject("unverified dependency"):
            _decision(db, scope, first, 2, kind="method", action="learning.withdraw")
            require(_blocked(db, scope) == {(first, 1), (first, 2), (joined, 1), (final, 1)},
                    "withdrawal leaked across independent branches")
            _edge(db, scope, unbound, first, source_rev=2)
        db.execute("SAVEPOINT replacement")
        _node(db, scope, first, [origin], rev=2)
        require(_blocked(db, scope) == {(first, 1), (joined, 1), (final, 1)},
                "an old consumer followed a replacement silently")
        with reject("unverified dependency"):
            _edge(db, scope, unbound, first)
        with reject("unverified dependency"):
            _edge(db, scope, unbound, joined)
        _edge(db, scope, unbound, first, source_rev=2)
        _decision(db, scope, unbound, 1, kind="method")
        require((unbound, 1) not in _blocked(db, scope), "new version incorrectly blocked")
        db.execute("ROLLBACK TO replacement")
        db.execute("RELEASE replacement")
        db.commit()
        lost = {(item, 1) for item in (origin, first, second, joined, final)}
        db.execute("BEGIN IMMEDIATE")
        _retract(db, scope, 1)
        require(_blocked(db, scope) == lost, "lost acceptance did not propagate")
        for revoked in (origin, final):
            with reject("unverified dependency"):
                _edge(db, scope, unbound, revoked)
        db.rollback()
        require(not _blocked(db, scope), "failed withdrawal consumed sources")
        db.execute("BEGIN IMMEDIATE")
        _retract(db, scope, 1)
        db.commit()
        with sandbox() as reopened:
            db.backup(reopened)
            require(_blocked(reopened, scope) == lost, "reopen resurrected a dependent")
            require(not reopened.execute("PRAGMA foreign_key_check").fetchone(), "broken dependencies")
    return cases
