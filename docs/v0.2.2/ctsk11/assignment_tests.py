"""Synthetic CTSK 10 reservations and CTSK 11 method admission probes."""
import json
import runpy
import sqlite3
import sys
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
B2 = HERE.parent / "ctsk10"
base = SimpleNamespace(**runpy.run_path(str(HERE.parents[1] / "v0.2.1/ctsk9/constraint_tests.py")))
# Load the frozen helper with the same module name by path, never by module cache.
sys.path.insert(0, str(B2))
try:
    import identity_tests as roles
    old = SimpleNamespace(**runpy.run_path(str(B2 / "assignment_tests.py")))
finally:
    sys.path.pop(0)

_id, _sha, _json = roles._id, roles._sha, base._json
_require, _undo = roles._require, roles._undo
LOCAL = dict(channel="local", meter="local")


def _project(db, size=1):
    owner, = db.execute("SELECT owner_id FROM personal_home").fetchone()
    project = owner, _id(db)
    sessions = [_id(db) for _ in range(size)]
    sessions[0] = _sha(_json(["task_space_v1", *project, "session"]))[:32]
    base._seed(db, project, sessions)
    return project, sessions


def _prepare(db, project, sid):
    task, assignment = _id(db), _id(db)
    run = _sha(task + "local")
    db.execute("INSERT INTO assignment_origin VALUES(?,?,?,?,?)", (*project, task, sid, assignment))
    msg = old._root(db, project, sid, task)
    db.execute("INSERT INTO dispatch_gates VALUES(?,?,?,?,'local',1,0,1)", (*project, task, run))
    old._approve(db, project, sid, task, run, "checklist", dict(input=msg, action="checklist"))
    db.execute("INSERT INTO session_turns VALUES(?,?,?,1,1,'Test','queued','[]',?)", (*project, sid, task))
    db.execute("INSERT INTO task_runs VALUES(?,?,?,?,1,1,1,?,?,?,1,'Test','')",
               (*project, task, sid, run, msg, _sha(task)))
    db.execute("INSERT INTO execution_routes VALUES(?,'{}','{}',?)", (run, _sha("route")))
    db.execute("""INSERT INTO task_units(execution_id,ordinal,mode,unit,max_calls,state)
                  VALUES(?,1,'work','checklist',1,'queued')""", (run,))
    return task, assignment, run


def seed10(db):
    """Create one parked B2 assignment using only pre-migration records."""
    _require(db.execute("PRAGMA user_version").fetchone() == (10,), "expected CTSK 10")
    db.execute("SAVEPOINT seed_b2")
    try:
        project, (sid,) = _project(db)
        deps = [old._skill(db, project, sid), old._skill(db, project, sid)]
        bot = roles.seed(db, *project, old._config(LOCAL, deps))
        task, assignment, run = _prepare(db, project, sid)
        old._assignment(db, project, sid, task, assignment, run, bot, LOCAL, deps)
        db.execute("UPDATE dispatch_gates SET held=1,gate_revision=2 WHERE run_id=?", (run,))
        _require(not db.execute("PRAGMA foreign_key_check").fetchone(), "broken B2 assignment")
    except Exception:
        db.execute("ROLLBACK TO seed_b2")
        raise
    finally:
        db.execute("RELEASE seed_b2")


def _identity(method):
    source = method.get("ref", method)
    return method["kind"], source.get("key", source.get("id")), source["version"], method["digest"]


def _scope(db, project, method, bot=None):
    db.execute("INSERT INTO method_scope VALUES(?,?,?,?,?,?,?,?)",
               (*project, *_identity(method), bot, _sha(_id(db))))


def _disable(db, project, method, recipient=""):
    db.execute("INSERT INTO method_disable VALUES(?,?,?,?,?,?,?,?)",
               (*project, *_identity(method), recipient, _sha(_id(db))))


def _directory(db, project, label):
    import directory_tests
    raw = directory_tests.grant(db, *project, label)
    spec = dict(kind="directory", ref=json.loads(raw), digest=_sha(raw), required=True, purpose="read")
    _scope(db, project, spec)
    return spec


def _role(db, owner):
    bot, draft = _id(db), _id(db)
    roles._create(db, owner, bot)
    roles._draft(db, owner, bot, draft)
    return bot, draft


def _config(db, project, role, methods, route=LOCAL):
    seal, = db.execute("SELECT digest FROM bot_draft WHERE owner_id=? AND bot_id=? AND draft_id=?",
                       (project[0], *role)).fetchone()
    integers = [m for m in methods if m["kind"] == "skill"]
    return dict(old._config(route, integers), role_digest=seal, instruction_revision=1,
                actions=["checklist" if route == LOCAL else "text"], methods=methods,
                method_digest=_sha(_json(methods)), method_count=len(methods))


def _bind(db, project, role, methods, route=LOCAL, revision=1):
    config = _config(db, project, role, methods, route)
    bot, draft = role
    trial = roles._trial(db, *project, *role, config=config, expected=revision-1)
    roles._sample(db, *project, trial, config)
    if revision == 1:
        roles._publish(db, *project, bot, trial, draft)
    roles._enable(db, *project, bot, trial, binding=revision, expected=revision-1)
    for stage in (1, 2):
        roles._read(db, *project, bot, stage)
    return trial


def _assign(db, project, sid, root, bot, methods, *, route=LOCAL, rows=None, head=True, bad_hash=False,
            order_digest=None, signed_config=None):
    task, assignment, run = root
    key = *project, task, run, assignment
    order_digest = order_digest or _sha(_json(methods))
    if head:
        db.execute("INSERT INTO assignment_order VALUES(?,?,?,?,?,?,?)", (*key, len(methods), order_digest))
        for i, item in enumerate(methods if rows is None else rows, 1):
            db.execute("INSERT INTO assignment_method VALUES(?,?,?,?,?)", (*project, assignment, i, _json(item)))
    version, revision, grant, control, config_hash = db.execute("""
        SELECT v.version,b.binding_rev,b.grant_epoch,b.control_epoch,v.config_digest
        FROM bot_binding b JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
        WHERE b.owner_id=? AND b.space_id=? AND b.bot_id=?""", (*project, bot)).fetchone()
    goal, acceptance = db.execute("SELECT goal,acceptance_json FROM tasks WHERE owner_id=? AND task_id=?",
                                  (project[0], task)).fetchone()
    kind = "local" if route == LOCAL else "bot_model"
    inputs = (*project, task, sid, run, assignment, kind, bot, version, revision, grant, 1, control, 1, _id(db))
    checks = (_sha(goal), _sha(acceptance), _sha("criteria"), 3, _json(route))
    deps = _json([m for m in methods if m["kind"] == "skill"])
    digest = _sha(_json(["assignment.v11", *inputs, *checks, _sha(deps), signed_config or config_hash,
                         len(methods), _sha("[]") if bad_hash else order_digest]))
    if kind == "local":
        db.execute("INSERT INTO task_operations VALUES(?,?,?,?,'b2.assignment.v1',?,1)",
                   (*project, task, task, digest))
    op = roles.operation(db, *project, bot, "assignment.request", request_digest=digest, target_id=inputs[-1])
    db.execute("INSERT INTO assignment VALUES(" + ",".join(["?"] * 24) + ")",
               (*inputs, op, digest, *checks, deps, _sha(deps)))


def _visible(db, root, expected):
    task, _, run = root
    for view in ("bot_dispatch_eligible", "bot_claimable", "dispatch_open", "bot_live_claim"):
        found = db.execute(f"SELECT 1 FROM {view} WHERE task_id=? AND run_id=?", (task, run)).fetchall()
        _require(found == ([(1,)] if expected else []), f"{view} eligibility")
    blocked = db.execute("SELECT 1 FROM dispatch_blocked WHERE task_id=?", (task,)).fetchall()
    _require(blocked == ([] if expected else [(1,)]), "member escaped into ordinary dispatch")


def _legacy(db, rejects):
    _require(not db.execute("SELECT * FROM legacy_bot_mismatch").fetchall(), "incomplete B2 manifest")
    for table in ("legacy_bot_trial", "legacy_bot_binding", "legacy_assignment"):
        _require(db.execute(f"SELECT 1 FROM {table}").fetchone(), "empty " + table)
        for statement in (f"DELETE FROM {table}", f"UPDATE {table} SET space_id=space_id",
                          f"INSERT OR REPLACE INTO {table} SELECT * FROM {table}"):
            with rejects("sealed B2 manifest"):
                db.execute(statement)
    owner, space, task, assignment, run, deps = db.execute("""
       SELECT owner_id,space_id,task_id,assignment_id,run_id,dependencies FROM assignment
       JOIN dispatch_gates USING(owner_id,space_id,task_id,run_id,kind) WHERE kind='local' AND held=1
       AND json_array_length(dependencies)=2""").fetchone()
    with _undo(db, "unpark_b2"):
        db.execute("UPDATE dispatch_gates SET held=0,gate_revision=3 WHERE run_id=?", (run,))
        old._claim(db, (owner, space), assignment, epochs=(1, 1, 3))
        _visible(db, (task, assignment, run), True)
        with rejects("closed assignment"):
            db.execute("INSERT INTO assignment_order VALUES(?,?,?,?,?,0,?)",
                       (owner, space, task, run, assignment, _sha("[]")))
        _disable(db, (owner, space), json.loads(deps)[0])
        _visible(db, (task, assignment, run), False)


def _receipt(db, project, root, methods, rejects):
    task, assignment, run = root
    items = [dict(ordinal=i, digest=m["digest"], action=a)
             for i, (m, a) in enumerate(zip(methods, ("view", "adopt")), 1)]
    result = _json(dict(methods=items))
    attempt = _json(["tool", run, 0])
    evidence = _sha("output")
    sql = "INSERT INTO method_use VALUES(?,?,?,?,?,?,?,?,?,?,?)"

    def record(i, action, corrupt=False):
        proof = _sha(_json([task, run, attempt, 1, _sha(result), evidence, _sha(_json(methods)), i,
                            _json(items[i-1])]))
        db.execute(sql, (*project, _id(db), task, run, assignment, i, 1, attempt, action,
                         _sha("other") if corrupt else proof))

    with rejects("missing verified method receipt"):
        record(1, "view")
    db.execute("UPDATE task_units SET state='completed',output_hash=?,evidence=? WHERE execution_id=?",
               (_sha(result), evidence, run))
    db.execute("UPDATE tool_journal SET state='completed',result_json=?,result_hash=? WHERE execution_id=?",
               (result, _sha(result), run))
    for wrong in ("adopt", "check"):
        with rejects("missing verified method receipt"):
            record(1, wrong)
    with rejects("missing verified method receipt"):
        record(2, "adopt", True)
    record(1, "view")
    record(2, "adopt")
    _require(db.execute("SELECT action FROM method_use_eligible WHERE assignment_id=?",
                        (assignment,)).fetchall() == [("adopt",)], "mere viewing credited")


def _empty_checklist(db, rejects):
    project, (sid,) = _project(db)
    role = _role(db, project[0])
    bot, _ = role
    config = _config(db, project, role, [])
    for missing in ("methods", "method_count", "method_digest"):
        with rejects("invalid trial"):
            roles._trial(db, *project, *role, config={k: v for k, v in config.items() if k != missing})
    _bind(db, project, role, [])
    root = _prepare(db, project, sid)
    _, assignment, run = root
    for defect in (dict(head=False), dict(order_digest=_sha("wrong order"))):
        with rejects("invalid assignment admission"):
            _assign(db, project, sid, root, bot, [], **defect)
    _assign(db, project, sid, root, bot, [])
    header = db.execute("""SELECT method_count,method_digest,methods,dependencies
        FROM assignment_complete_order JOIN assignment USING(owner_id,space_id,task_id,run_id,assignment_id)
        WHERE owner_id=? AND space_id=? AND assignment_id=?""", (*project, assignment)).fetchone()
    _require(header == (0, _sha("[]"), "[]", "[]"), "missing explicit empty checklist order")
    old._claim(db, project, assignment)
    _visible(db, root, True)
    old._dispatch(db, run)
    db.execute("UPDATE task_units SET state='running' WHERE execution_id=?", (run,))
    _require(db.execute("SELECT execution_key FROM assignment_attempt WHERE assignment_id=?",
                        (assignment,)).fetchall() == [(run,)], "empty checklist failed to dispatch")


def _directory_cases(db, rejects):
    import directory_tests
    project, (sid, other) = _project(db, 2)
    methods = [_directory(db, project, label) for label in ("first", "second")]
    role = _role(db, project[0])
    bot, draft = role
    config = _config(db, project, role, methods)
    for bad in (old._config(LOCAL), dict(config, method_count=1), dict(config, method_digest=_sha("bad")),
                dict(config, role_digest=_sha("other"))):
        with rejects("invalid trial"):
            roles._trial(db, *project, *role, config=bad)
    first = methods[0]
    for bad in ([first, first], [dict(first, purpose="execute")], [dict(first, required=False)],
                [dict(first, ref=dict(first["ref"], epoch=0))], [dict(first, ref=dict(first["ref"], version=1))]):
        with rejects("stale trial scope"):
            roles._trial(db, *project, *role, config=_config(db, project, role, bad))

    trial = roles._trial(db, *project, *role, config=config)
    steps = [
        ("trial not verified", lambda: roles._finish(db, *project, trial)),
        ("not publishable", lambda: roles._publish(db, *project, bot, trial, draft)),
        ("binding not verified", lambda: roles._enable(db, *project, bot, trial)),
        ("stale readback", lambda: roles._read(db, *project, bot, 1)),
        ("stale readback", lambda: roles._read(db, *project, bot, 2)),
    ]
    for reason, advance in steps:
        with rejects(reason):
            directory_tests.revoke(db, *project)
            advance()
        advance()

    root = _prepare(db, project, sid)
    task, assignment, run = root
    _require(db.execute("SELECT 1 FROM dispatch_blocked WHERE task_id=?", (task,)).fetchone(),
             "reserved root admitted before assignment")
    for override in (dict(head=False), dict(rows=[]), dict(rows=methods[1:]),
                     dict(rows=methods[::-1]), dict(bad_hash=True)):
        with rejects("invalid assignment admission"):
            _assign(db, project, sid, root, bot, methods, **override)
    # Both orders have correct counts, digests and integer subsets. Neither
    # equals the directory methods frozen in the verified trial.
    for changed in ([], methods[::-1]):
        with rejects("invalid assignment admission"):
            _assign(db, project, sid, root, bot, changed)
    _assign(db, project, sid, root, bot, methods)
    _require(db.execute("SELECT dependencies FROM assignment WHERE assignment_id=?",
                        (assignment,)).fetchone() == ("[]",), "directory polluted integer list")
    with rejects("fixed assignment method"):
        db.execute("UPDATE assignment_method SET ordinal=3 WHERE assignment_id=?", (assignment,))
    with rejects("keep assignment method"):
        db.execute("DELETE FROM assignment_method WHERE assignment_id=?", (assignment,))
    with rejects("closed or invalid method order"):
        db.execute("INSERT OR REPLACE INTO assignment_method SELECT owner_id,space_id,assignment_id,ordinal,spec "
                   "FROM assignment_method WHERE assignment_id=?",
                   (assignment,))

    start = "UPDATE task_units SET state='running' WHERE execution_id=?"
    with rejects("unit requires current claim"):
        db.execute(start, (run,))
    old._claim(db, project, assignment)
    _visible(db, root, True)
    with _undo(db, "allowed"):
        old._claim(db, project, assignment, generation=2)
        old._dispatch(db, run)
        db.execute(start, (run,))
        _receipt(db, project, root, methods, rejects)
        directory_tests.revoke(db, *project)
        _require(not db.execute("SELECT 1 FROM method_use_eligible WHERE assignment_id=?",
                                (assignment,)).fetchone(), "withdrawn contribution eligible")
        _require(db.execute("SELECT count(*) FROM method_use WHERE assignment_id=?",
                            (assignment,)).fetchone() == (2,), "lost historical use")

    directory_tests.revoke(db, *project)
    _visible(db, root, False)
    with rejects("invalid assignment admission"):
        _assign(db, project, other, _prepare(db, project, other), bot, methods)
    with rejects("stale assignment claim"):
        old._claim(db, project, assignment, generation=2)
    with rejects("dispatch closed"):
        old._dispatch(db, run)
    with rejects("unit requires current claim"):
        db.execute(start, (run,))
    with rejects("member unit must queue"):
        db.execute("INSERT INTO task_units(execution_id,ordinal,mode,unit,max_calls,state) "
                   "VALUES(?,2,'work','checklist',1,'running')", (run,))
    _require(not db.execute("SELECT 1 FROM assignment_attempt WHERE assignment_id=?", (assignment,)).fetchone(),
             "stale call charged")

    # Removing all methods requires a fresh trial, enable and both readbacks.
    # The earlier configuration cannot sign the new assignment or revive its old root.
    _bind(db, project, role, [], revision=2)
    new = _prepare(db, project, other)
    with rejects("invalid assignment admission"):
        _assign(db, project, other, new, bot, [], signed_config=_sha(_json(config)))
    _assign(db, project, other, new, bot, [])
    old._claim(db, project, new[1], epochs=(1, 2, 1))
    _visible(db, new, True)
    _visible(db, root, False)


def _publish_v2(db, project, sid, first, same_package=False):
    slug = first["id"]
    task = _id(db)
    run = _sha(task + "publish")
    digest = first["digest"] if same_package else _sha(slug + "v2")
    old._root(db, project, sid, task)
    old._approve(db, project, sid, task, run, "skill.publish",
                 dict(slug=slug, version=2, package_hash=digest, session=sid, previous_active_version=1))
    db.execute("""INSERT INTO skills(owner_id,space_id,slug,version,package_hash,approval_id,
                   previous_active_version,privacy_mode,scope_json) VALUES(?,?,?,2,?,?,1,'local_only','{}')""",
               (*project, slug, digest, run))
    for state in ("frozen", "approved"):
        db.execute("UPDATE skills SET state=? WHERE approval_id=?", (state, run))
    old._dispatch(db, run)
    db.execute("UPDATE skills SET state='publishing',publish_id=?,archive_ref=? WHERE approval_id=?",
               (run, f"skills/{slug}/archive/v2/SKILL.md", run))
    db.execute("UPDATE tool_journal SET state='completed',result_json='{}',result_hash=? WHERE execution_id=?",
               (digest, run))
    db.execute("UPDATE skills SET state='archived' WHERE owner_id=? AND space_id=? AND slug=? AND version=1",
               (*project, slug))
    db.execute("UPDATE skills SET state='active' WHERE approval_id=?", (run,))
    return dict(first, version=2, digest=digest)


def _mixed(db, rejects):
    import directory_tests
    project, (sid,) = _project(db)
    role = _role(db, project[0])
    bot, _ = role
    first, last = [old._skill(db, project, sid) for _ in range(2)]
    guidance = _directory(db, project, "middle")
    methods = [first, guidance, last]
    for skill in (first, last):
        _scope(db, project, skill)
    for deps in ([last, first], [first], [], methods):
        with rejects("stale trial scope"):
            config = dict(_config(db, project, role, methods), dependencies=deps)
            roles._trial(db, *project, *role, config=config)
    _bind(db, project, role, methods)
    root = _prepare(db, project, sid)
    _assign(db, project, sid, root, bot, methods)
    old._claim(db, project, root[1])
    _visible(db, root, True)
    _require(db.execute("SELECT object_id FROM assignment_dependency WHERE assignment_id=? ORDER BY ordinal",
                        (root[1],)).fetchall() == [(first["id"],), (last["id"],)], "mixed projection")
    # When the second read fails, recovery must check the previous list
    # at each stage. Disable only the method missing from the replacement.
    trial = roles._trial(db, *project, *role, expected=1, config=_config(db, project, role, [first]))
    roles._finish(db, *project, trial)
    roles._enable(db, *project, bot, trial, expected=1, binding=2)
    roles._read(db, *project, bot, 1)
    roles._read(db, *project, bot, 2, phase="failed")
    for stage in (3, 4):
        with rejects("stale readback"):
            directory_tests.revoke(db, *project)
            roles._read(db, *project, bot, stage)
        roles._read(db, *project, bot, stage)
    _require(roles._binding(db, *project, bot) == (1, "verified", 2, 2), "failed conditional recovery")
    _visible(db, root, False)
    roles.control(db, *project, bot, "pause")
    with rejects("stale binding methods"):
        directory_tests.revoke(db, *project)
        roles.control(db, *project, bot, "resume")
    roles.control(db, *project, bot, "resume")


def _archive(db, rejects):
    from migration import sandbox
    db.execute("BEGIN IMMEDIATE")
    project, sessions = _project(db, 3)
    first = old._skill(db, project, sessions[0])
    _scope(db, project, first)
    team = [_role(db, project[0]) for _ in range(2)]
    roots = []
    for role, sid in zip(team, sessions):
        _bind(db, project, role, [first])
        root = _prepare(db, project, sid)
        _assign(db, project, sid, root, role[0], [first])
        old._claim(db, project, root[1])
        _visible(db, root, True)
        roots.append(root)
    db.commit()
    with _undo(db, "disable_one"):
        _disable(db, project, first, team[0][0])
        _visible(db, roots[0], False)
        _visible(db, roots[1], True)
    with _undo(db, "before_commit"):
        duplicate = _publish_v2(db, project, sessions[0], first, same_package=True)
        for root in roots:
            _visible(db, root, False)
        # Identical content does not transfer the scope to a different version.
        config = _config(db, project, team[0], [duplicate])
        with rejects("stale trial scope"):
            roles._trial(db, *project, *team[0], expected=1, config=config)
        _scope(db, project, duplicate)
        roles._trial(db, *project, *team[0], expected=1, config=config)
    for root in roots:
        _visible(db, root, True)
    old._dispatch(db, roots[0][2])
    db.execute("BEGIN IMMEDIATE")
    second = _publish_v2(db, project, sessions[0], first)
    db.commit()
    for root in roots:
        _visible(db, root, False)
        with rejects("stale assignment claim"):
            old._claim(db, project, root[1], generation=2)
    # The issued key can still settle and the archived package remains intact.
    db.execute("UPDATE tool_journal SET state='completed',result_hash=?,result_json='{}' WHERE execution_id=?",
               (_sha("{}"), roots[0][2]))
    with rejects("keep published package"):
        db.execute("DELETE FROM skills WHERE slug=? AND version=1", (first["id"],))
    with sandbox() as reopened:
        db.backup(reopened)
        for root in roots:
            _visible(reopened, root, False)
        reopened.execute("BEGIN IMMEDIATE")
        _scope(reopened, project, second, team[0][0])
        with _undo(reopened, "exclusive"):
            try:
                roles._trial(reopened, *project, *team[1], config=_config(reopened, project, team[1], [second]),
                             expected=1)
            except sqlite3.IntegrityError as error:
                _require("stale trial scope" in str(error), "wrong exclusive scope rejection")
            else:
                raise AssertionError("exclusive package shared")
        _bind(reopened, project, team[0], [second], revision=2)
        new = _prepare(reopened, project, sessions[2])
        _assign(reopened, project, sessions[2], new, team[0][0], [second])
        old._claim(reopened, project, new[1], epochs=(1, 2, 1))
        reopened.commit()
        _visible(reopened, new, True)
        for root in roots:
            _visible(reopened, root, False)
        _require(not reopened.execute("PRAGMA foreign_key_check").fetchone(), "archive foreign key")
    return 1


def _model(db, meter, rejects):
    project, (sid,) = _project(db)
    task = _id(db)
    root = task, _id(db), _sha(task)
    route, permit, budget = old._model_request(db, project, sid, task, meter)
    role = _role(db, project[0])
    method = old._skill(db, project, sid)
    _scope(db, project, method)
    with rejects("stale trial scope"):
        roles._trial(db, *project, *role, config=_config(db, project, role, [method], route))
    _bind(db, project, role, [], route)
    old._reserve_model(db, project, sid, task, root[1], budget)
    with rejects("invalid assignment admission"):
        _assign(db, project, sid, root, role[0], [method], route=dict(route, permit=permit))
    _assign(db, project, sid, root, role[0], [], route=dict(route, permit=permit))
    db.execute("INSERT INTO dispatch_gates VALUES(?,?,?,?,'bot_model',1,0,1)", (*project, task, root[2]))
    attempt = dict(status="running", dispatch="may_have_sent", purpose="space_reasoning",
                   channel=route["billing"], provider=route["provider"], auth_method=route["auth_method"],
                   config_revision=1, usage_pending=True,
                   usage=dict.fromkeys(["input", "output", "total", "cost_micros"]))
    start = """UPDATE tasks SET state='running',revision=2,budget_json=json_set(budget_json,
               '$.attempts.'||task_id,json(?)) WHERE owner_id=? AND space_id=? AND task_id=?"""
    with rejects("model dispatch requires current claim"):
        db.execute(start, (_json(attempt), *project, task))
    old._claim(db, project, root[1])
    db.execute(start, (_json(attempt), *project, task))
    if meter == "rounds":
        sql = "INSERT INTO api_rounds VALUES(?,?,?,1,?,'claimed','{}')"
        with rejects("dispatch closed"):
            roles.control(db, *project, role[0], "pause")
            db.execute(sql, (*project, task, _sha("round")))
        db.execute(sql, (*project, task, _sha("round")))
    _require(db.execute("SELECT count(*) FROM assignment_attempt WHERE assignment_id=?",
                        (root[1],)).fetchone() == (1,), "wrong request count")


def run(db):
    """Exercise all actions with the full set of trusted fixture functions."""
    roles._isolated(db)
    _require(not db.in_transaction and db.execute("PRAGMA user_version").fetchone() == (11,), "not CTSK 11")
    refused = 0

    @contextmanager
    def rejects(reason):
        nonlocal refused
        with _undo(db, "negative_method_probe"):
            try:
                yield
            except sqlite3.IntegrityError as exc:
                _require(reason in str(exc), f"expected {reason}, got {exc}")
                refused += 1
            else:
                raise AssertionError("unexpected success: " + reason)

    _legacy(db, rejects)
    project = db.execute("SELECT owner_id,space_id FROM legacy_assignment LIMIT 1").fetchone()
    db.execute("BEGIN IMMEDIATE")
    db.execute("INSERT INTO assignment_order VALUES(?,?,?,?,?,2,?)",
               (*project, _id(db), _sha("orphan"), _id(db), _sha("[]")))
    try:
        db.commit()
    except sqlite3.IntegrityError as exc:
        _require("FOREIGN KEY constraint failed" in str(exc), "wrong deferred rejection")
        db.rollback()
        refused += 1
    else:
        raise AssertionError("orphan order committed")
    _require(not db.execute("SELECT 1 FROM assignment_order WHERE run_id=?", (_sha("orphan"),)).fetchone(),
             "orphan order residue")
    for meter in ("single", "rounds"):
        with _undo(db, "model"):
            _model(db, meter, rejects)
            _require(not db.execute("PRAGMA foreign_key_check").fetchone(), "model foreign key")
    for probe in (_empty_checklist, _directory_cases, _mixed):
        with _undo(db, "local_methods"):
            probe(db, rejects)
            _require(not db.execute("PRAGMA foreign_key_check").fetchone(), "local method foreign key")
    extra = _archive(db, rejects)
    _require(not db.execute("PRAGMA foreign_key_check").fetchone(), "assignment foreign key")
    return refused + extra
