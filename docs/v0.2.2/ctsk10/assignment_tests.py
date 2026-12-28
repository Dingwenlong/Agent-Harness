"""CTSK 10. Exercise only a synthetic in-memory copy, with real CTSK 9 receipts."""
import runpy
import sqlite3
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace

from identity_tests import (
    _id, _isolated, _json, _require, _sha, _undo, bind, control, operation, profile_control, seed,
)


def _config(route, dependencies=()):
    return dict(instructions="inspect", actions=["read"], dependencies=dependencies,
                budget=dict(max_calls=3), route=route)


def _assignment(db, project, session, task, assignment, run, bot, route, dependencies=(), **override):
    owner, space = project
    intent = _id(db)
    digest = _sha(_json([intent, task, run, dependencies]))
    if route["channel"] == "local":
        db.execute("INSERT INTO task_operations VALUES(?,?,?,?,'b2.assignment.v1',?,1)",
                   (*project, task, task, digest))
    op = operation(db, owner, space, bot, "assignment.request", request_digest=digest, target_id=intent)
    goal, acceptance = db.execute("SELECT goal,acceptance_json FROM tasks WHERE owner_id=? AND task_id=?",
                                  (owner, task)).fetchone()
    values = dict(owner_id=owner, space_id=space, task_id=task, session_id=session, run_id=run,
                  assignment_id=assignment, kind="local" if route["channel"] == "local" else "bot_model",
                  bot_id=bot, version=1, binding_rev=1, grant_epoch=1, profile_epoch=1, binding_epoch=1,
                  project_epoch=1, intent_id=intent, op_ref=op, request_digest=digest,
                  input_digest=_sha(goal), acceptance_digest=_sha(acceptance), evidence_digest=_sha("criteria"),
                  max_attempts=3, route=_json(route), dependencies=_json(dependencies),
                  dependency_digest=_sha(_json(dependencies)))
    values.update(override)
    db.execute(f"INSERT INTO assignment({','.join(values)}) VALUES({','.join(':'+k for k in values)})", values)


def _claim(db, project, assignment, generation=1, epochs=(1, 1, 1), expiry=60000):
    db.execute("""INSERT INTO assignment_claim VALUES(?,?,?,?,?,?,
                  CAST(unixepoch('subsec')*1000 AS INTEGER)+?,?,?,?)""",
               (*project, assignment, generation, _sha(_id(db)), _sha(_id(db)), expiry, *epochs))


def _heads(db):
    return {space: (head, epoch) for space, head, epoch in db.execute(
        "SELECT space_id, head, auth_epoch FROM console_heads")}


def _root(db, project, sid, task, budget=None):
    owner, space = project
    model = budget is not None
    privacy = "sync_to_platform" if model else "local_only"
    msg = _sha(_json([owner, task, "input"])) if model else _id(db)
    scope = _json(dict(privacy_mode=privacy, owner_id=owner, source_spaces=[space],
                       source_refs=[dict(resource_ref=msg, revision=1, space_id=space, policy_revision=1)],
                       policy_revision=1))
    grant = dict(writer_protocol=4)
    if not model:
        grant.update(action="checklist", space_revision=1, policy_revision=1, task_mode="work")
        budget = dict(limit=1, spent=0, network=False, attempts={}, max_model_attempts=0, model_spent=0)
    db.execute("""INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
                  body_json,privacy_mode,scope_json,operation_id,origin_device_id)
                  VALUES(?,?,?,?,?,(SELECT count(*)+1 FROM messages),'human','{"text":"Test"}',?,?,?,?)""",
               (*project, sid, msg, task, privacy, scope, msg, _id(db)))
    db.execute("""INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
                  submit_hash,goal,grant_json,state,acceptance_json,privacy_mode,scope_json,budget_json)
                  VALUES(?,?,?,?,?,?,?,'Test',?,?,'{"revision":1,"scope":{},"criteria":["review"]}',?,?,?)""",
               (*project, sid, task, space, task, _sha(task), _json(grant),
                "blocked" if model else "queued", privacy, scope, _json(budget)))
    if model:
        db.execute("""INSERT INTO personal_text(owner_id,space_id,session_id,task_id,message_id,
                      operation_key,intent_id,projection_ref,projection_version,task_mode,purpose,
                      space_revision,profile_revision,profile_digest,policy_revision)
                      VALUES(?,?,?,?,?,?,?,?,1,'work','space_reasoning',1,1,?,1)""",
                   (*project, sid, task, msg, task, task, task, _sha("profile")))
    return msg


def _reserve_model(db, project, sid, task, assignment, budget):
    db.execute("INSERT INTO assignment_origin VALUES(?,?,?,?,?)", (*project, task, sid, assignment))
    msg = _root(db, project, sid, task, budget)
    scope = dict(owner_id=project[0], privacy_mode="local_only", source_spaces=[project[1]],
                 policy_revision=1, source_refs=[dict(resource_ref=msg, revision=1,
                                                     space_id=project[1], policy_revision=1)])
    db.execute("""INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,
                  request_digest,model,scope_json,created_at_ms) VALUES (?,?,?,1,?,'fixture',?,1)""",
               (*project, task, budget["request_digest"], _json(scope)))


def _child(db, project, task):
    db.execute("""INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
                  parent_space_id,parent_task_id,goal,acceptance_json,privacy_mode,scope_json)
                  SELECT owner_id,space_id,session_id,?,space_id,task_id,space_id,task_id,
                         goal,acceptance_json,privacy_mode,scope_json
                  FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?""", (_id(db), *project, task))


def _resets(db, before, affected):
    after = _heads(db)
    changed = {space for space in after if after[space] != before[space]}
    _require(changed == set(affected), "wrong invalidated projects")
    for space in changed:
        head, epoch = after[space]
        _require(epoch > before[space][1] and db.execute("""SELECT task_id,class FROM console_changes
                 WHERE space_id=? AND seq=?""", (space, head)).fetchone() == (None, "reset"), "stale member row")


def _visible(db, task, state):
    rows = db.execute("SELECT status FROM bot_model_status WHERE task_id=?", (task,)).fetchall()
    _require(rows == ([(state,)] if state else []), "model read grant and network permit conflated")


def _network_probes(db, base, project, sid, task, assignment, api, rejects):
    # Exercise a real next API round. Establish its normal admission first,
    # so rejection cannot be credited to a missing tool result or budget.
    if api:
        db.execute("""UPDATE api_rounds SET state='tool',usage='{"total":10}'
                      WHERE task_id=? AND round=1""", (task,))
        key = _sha(task + "tool")
        _approve(db, project, sid, task, key, "calculate", {})
        _dispatch(db, key)
        db.execute("UPDATE tool_journal SET state='completed',result_json='{}',result_hash=? WHERE execution_id=?",
                   (_sha("result"), key))
        second = "INSERT INTO api_rounds VALUES(?,?,?,2,?,'claimed','{}')"
        args = (*project, task, _sha("round2"))
        with _undo(db, "allowed"):
            db.execute(second, args)
            _require(db.execute("SELECT count(*) FROM assignment_attempt WHERE assignment_id=?",
                                (assignment,)).fetchone() == (3,), "round, tool and round not linked")
    for kind in ("source", "target"):
        base._policy(db, kind, sid, revision=2, epoch=2, scope="none", project=project)
    _require(db.execute("SELECT 1 FROM bot_live_claim WHERE task_id=?", (task,)).fetchone(),
             "inactive claim before permit change")
    for change in ("rotate", "delete", "no_model"):
        with _undo(db, "permit_" + change):
            before = _heads(db)
            if change == "rotate":
                db.execute("UPDATE model_access SET permit=? WHERE session_id=?", (_sha("other"), sid))
            elif change == "delete":
                db.execute("DELETE FROM model_access WHERE session_id=?", (sid,))
            else:
                db.execute("""INSERT INTO task_profiles VALUES(?,?,2,'{"no_model":true,"required":""}')""", project)
            if change != "no_model":
                _resets(db, before, [project[1]])
            _visible(db, task, "running")
            for view in ("bot_dispatch_eligible", "dispatch_open", "bot_live_claim"):
                _require(not db.execute(f"SELECT 1 FROM {view} WHERE task_id=?", (task,)).fetchone(),
                         "permit change left dispatch open")
            with rejects("stale assignment claim"):
                _claim(db, project, assignment, generation=2)
            if api:
                with rejects("dispatch closed"):
                    db.execute(second, args)


def _model_request(db, project, sid, task, meter):
    permit, = db.execute("SELECT permit FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
                         (*project, sid)).fetchone()
    # Both use the same provider and model. The project's network grant is
    # independent from the credential and billing pair in dispatch_inner.
    api = meter == "rounds"
    account = "OpenAI" if api else "ChatGPT 0001"
    instructions = "https://api.openai.com/v1/chat/completions" if api else "Text only."
    route = dict(channel="model", meter=meter, model="fixture", config_revision=1,
                 provider="openai", billing="api_project" if api else "chatgpt_plan",
                 auth_method="api_key" if api else "chatgpt_oauth", account=_sha(account))
    request = (["api_project_v1", *project, 1, task, account, "fixture", instructions, permit, "Test"]
               if api else ["personal_text_v1", "chatgpt_plan", *project, 1, task, account,
                            "fixture", instructions, "Test"])
    budget = dict(version="personal_text_v1", max_model_attempts=6 if api else 1, attempts={},
                  deadline_ms=120001, request_digest=_sha(_json(["session_v1", sid, _sha(_json(request))])),
                  account_label=account, instructions=instructions, enforcement="local_guard",
                  max_input_bytes=16384, max_output_bytes=65536)
    if api:
        budget["project_permit"] = permit
    return route, permit, budget


def _sibling(db, base, project, sid, bot, binding_route, first_permit, rejects):
    """One verified binding, a different session and an independently derived grant."""
    task, assignment = _id(db), _id(db)
    run = _sha(task + "run")
    route, permit, budget = _model_request(db, project, sid, task, binding_route["meter"])
    _require(route == binding_route and permit != first_permit, "missing sibling session")
    current = dict(route, permit=permit)
    with _undo(db, "second_session"):
        _reserve_model(db, project, sid, task, assignment, budget)
        for bad in (route, dict(route, permit=None), dict(route, permit=first_permit),
                    dict(current, model="changed"), dict(current, account=_sha("changed")),
                    dict(current, config_revision=2), dict(current, extra="unknown")):
            with rejects("invalid assignment admission"):
                _assignment(db, project, sid, task, assignment, run, bot, bad)
        # CTSK 9 requires both history directions to be revoked before
        # rotating model_access. Keep that guard enabled throughout the drill.
        for kind in ("source", "target"):
            base._policy(db, kind, sid, revision=2, epoch=2, scope="none", project=project)
        with rejects("invalid assignment admission"):
            db.execute("DELETE FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
                       (*project, sid))
            _assignment(db, project, sid, task, assignment, run, bot, current)
        with rejects("invalid assignment admission"):
            # Even when the access row and submitted route agree, a permit
            # issued to a different session cannot pass the live digest check.
            db.execute("UPDATE model_access SET permit=? WHERE owner_id=? AND space_id=? AND session_id=?",
                       (first_permit, *project, sid))
            _assignment(db, project, sid, task, assignment, run, bot, dict(route, permit=first_permit))
        _assignment(db, project, sid, task, assignment, run, bot, current)
        db.execute("INSERT INTO dispatch_gates VALUES(?,?,?,?,'bot_model',1,0,1)", (*project, task, run))
        _claim(db, project, assignment)
        _require(db.execute("SELECT count(*) FROM bot_live_claim WHERE assignment_id=?",
                            (assignment,)).fetchone() == (1,), "second session cannot claim")
        _require(not db.execute("PRAGMA foreign_key_check").fetchall(), "invalid sibling claim")


def _admit_model(db, base, project, other, sid, meter, rejects):
    owner, space = project
    task, assignment = _id(db), _id(db)
    run = _sha(task + "run")
    api = meter == "rounds"
    frozen, permit, budget = _model_request(db, project, sid, task, meter)
    route = dict(frozen, permit=permit)
    for bad in (route, dict(frozen, permit=None), dict(frozen, extra=1)):
        with rejects("invalid trial"):
            seed(db, owner, space, _config(bad))
    # Freeze each bad route in its own verified binding, so comparing against
    # the trial alone would let these mismatched reservations through.
    bad = [dict(billing="chatgpt_plan" if api else "api_project"),
           dict(auth_method="chatgpt_oauth" if api else "api_key"),
           dict(provider="anthropic"), dict(meter="single" if api else "rounds")]
    for change in bad:
        with rejects("invalid assignment admission"):
            changed = frozen | change
            invalid = seed(db, owner, space, _config(changed))
            _reserve_model(db, project, sid, task, assignment, budget)
            _assignment(db, project, sid, task, assignment, run, invalid, dict(changed, permit=permit))
    bot = seed(db, owner, space, _config(frozen))
    sibling, = db.execute("SELECT session_id FROM model_access WHERE owner_id=? AND space_id=? AND session_id<>?",
                          (*project, sid)).fetchone()
    _sibling(db, base, project, sibling, bot, frozen, permit, rejects)
    bind(db, owner, other, bot)
    before = _heads(db)
    db.execute("UPDATE bot_profile SET label='Renamed',display_rev=display_rev+1 WHERE owner_id=? AND bot_id=?",
               (owner, bot))
    _resets(db, before, [space, other])
    before = _heads(db)
    control(db, owner, other, bot, "pause")
    _resets(db, before, [other])

    for forbidden in ([_sha("wrong permit")] if api else [permit, None]):
        with rejects("invalid assignment admission"):
            _reserve_model(db, project, sid, task, assignment, dict(budget, project_permit=forbidden))
            _assignment(db, project, sid, task, assignment, run, bot, route)
    _reserve_model(db, project, sid, task, assignment, budget)
    gate = "INSERT INTO dispatch_gates VALUES(?,?,?,?,'bot_model',1,0,1)"
    with rejects("invalid bot model gate"):
        db.execute(gate, (*project, task, run))
    for change in (dict(input_digest=_sha("other")), dict(max_attempts=4), dict(binding_epoch=2),
                   dict(acceptance_digest=_sha("changed")), dict(dependency_digest=_sha("missing"))):
        with rejects("invalid assignment admission"):
            _assignment(db, project, sid, task, assignment, run, bot, route, **change)
    before = _heads(db)
    _assignment(db, project, sid, task, assignment, run, bot, route)
    _resets(db, before, [space])
    _require(any(row[0] == "assignment" and row[2] == "dispatch_gates"
                 for row in db.execute("PRAGMA foreign_key_check")), "unbound model gate")
    db.execute(gate, (*project, task, run))
    with rejects("fixed assignment"):
        db.execute("UPDATE assignment SET run_id=? WHERE assignment_id=?", (_sha("other"), assignment))
    return task, assignment, run, bot, route


def _completed_history(db, project, sid, task):
    result = _sha(_json([task, "Done"]))
    db.execute("""UPDATE personal_inference SET status='completed',answer='Done',finished_at_ms=2
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (*project, task))
    db.execute("""UPDATE tasks SET state='needs_review',revision=3,result_ref=?,
                  budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','completed'),
                  evidence_json=json_array(json_object('kind','text','result_ref',?,
                    'scope',json((SELECT scope_json FROM personal_inference WHERE task_id=?))))
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (result, result, task, *project, task))
    _visible(db, task, "completed")
    db.execute("UPDATE model_access SET permit=? WHERE session_id=?", (_sha("renewed"), sid))
    _visible(db, task, "completed")
    db.execute("DELETE FROM model_access WHERE session_id=?", (sid,))
    _visible(db, task, "completed")
    with _undo(db, "content_revoked"):
        db.execute("UPDATE personal_text SET grant_revision=2 WHERE task_id=?", (task,))
        _visible(db, task, None)
    with _undo(db, "archived"):
        db.execute("UPDATE session_heads SET archived=1 WHERE session_id=?", (sid,))
        _visible(db, task, None)


def _model(db, base, project, other, sid, meter, rejects):
    owner, space = project
    task, assignment, run, bot, route = _admit_model(db, base, project, other, sid, meter, rejects)
    api = meter == "rounds"
    live = "SELECT count(*) FROM bot_live_claim WHERE assignment_id=?"
    attempt = dict(status="running", dispatch="may_have_sent", purpose="space_reasoning",
                   channel=route["billing"], provider=route["provider"], auth_method=route["auth_method"],
                   config_revision=1, usage_pending=True,
                   usage=dict.fromkeys(["input", "output", "total", "cost_micros"]))
    start = """UPDATE tasks SET state='running',revision=2,budget_json=json_set(budget_json,
               '$.attempts.'||task_id,json(?))
               WHERE owner_id=? AND space_id=? AND task_id=?"""
    with rejects("model dispatch requires current claim"):
        db.execute(start, (_json(attempt), *project, task))
    with rejects("stale assignment claim"):
        _claim(db, project, assignment, expiry=-1)
    _claim(db, project, assignment)
    with rejects("stale assignment claim"):
        _claim(db, project, assignment)
    with rejects("changed model billing route"):
        swapped = dict(attempt, channel="chatgpt_plan" if api else "api_project")
        db.execute(start, (_json(swapped), *project, task))
    db.execute(start, (_json(attempt), *project, task))
    _require(db.execute("SELECT task_id FROM bot_model_status").fetchall() == [(task,)], "wrong model roots")
    _require(not db.execute("SELECT task_id FROM project_status WHERE task_id=?", (task,)).fetchone(),
             "model leaked into local root view")
    _require(db.execute("SELECT run_id FROM dispatch_open WHERE run_id=?", (run,)).fetchone() == (run,),
             "model missing open gate")
    with rejects("assignment cannot have children"):
        _child(db, project, task)
    count = "SELECT count(*) FROM assignment_attempt WHERE assignment_id=?"
    if api:
        _require(db.execute(count, (assignment,)).fetchone() == (0,), "charged API parent")
        db.execute("INSERT INTO api_rounds VALUES(?,?,?,1,?,'claimed','{}')", (*project, task, _sha("round1")))
    _require(db.execute(count, (assignment,)).fetchone() == (1,), "wrong request count")
    with rejects("fixed attempt"):
        db.execute("UPDATE assignment_attempt SET round=5 WHERE assignment_id=?", (assignment,))
    with rejects("attempt has no live claim"):
        db.execute("INSERT INTO assignment_attempt VALUES(?,?,?,1,'tool',?,0,?)",
                   (*project, assignment, _sha("wrong tool"), _sha("wrong hash")))
    with _undo(db, "network_probes"):
        _network_probes(db, base, project, sid, task, assignment, api, rejects)

    db.execute("UPDATE dispatch_gates SET held=1,gate_revision=2 WHERE run_id=?", (run,))
    if api:
        db.execute("""UPDATE api_rounds SET state='answer',usage='{"total":10}'
                      WHERE owner_id=? AND space_id=? AND task_id=? AND round=1""", (*project, task))
        with rejects("dispatch closed"):
            db.execute("INSERT INTO api_rounds VALUES(?,?,?,2,?,'claimed','{}')", (*project, task, _sha("round2")))
    _require(db.execute("SELECT task_id FROM dispatch_blocked WHERE task_id=?", (task,)).fetchone() == (task,),
             "held root not blocked")
    with rejects("stale assignment claim"):
        _claim(db, project, assignment, 2, (1, 1, 2))
    db.execute("UPDATE dispatch_gates SET held=0,gate_revision=3 WHERE run_id=?", (run,))
    _require(db.execute(live, (assignment,)).fetchone() == (0,), "old execution revived on release")
    _claim(db, project, assignment, 2, (1, 1, 3))
    profile_control(db, owner, bot, "pause")
    _require(db.execute(live, (assignment,)).fetchone() == (0,), "paused member still live")
    _require(db.execute("SELECT task_id FROM bot_model_status").fetchall() == [(task,)], "pause hid receipt")
    profile_control(db, owner, bot, "resume")
    with rejects("stale assignment claim"):
        _claim(db, project, assignment, 3, (1, 1, 3))
    _claim(db, project, assignment, 3, (3, 1, 3))
    before = _heads(db)
    control(db, owner, space, bot, "revoke")
    _resets(db, before, [space])
    with rejects("stale assignment claim"):
        _claim(db, project, assignment, 4, (3, 2, 3))
    _require(db.execute(count, (assignment,)).fetchone() == (1,), "recovery counted another attempt")
    for kind in ("source", "target"):
        base._policy(db, kind, sid, revision=2, epoch=2, scope="none", project=project)
    with _undo(db, "completed"):
        _completed_history(db, project, sid, task)
    before = _heads(db)
    db.execute("UPDATE model_access SET permit=? WHERE session_id=?", (_sha("changed"), sid))
    _resets(db, before, [space])
    _visible(db, task, "running")
    db.execute("""UPDATE personal_inference SET status='stopped',error_code='STOPPED',finished_at_ms=2
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (*project, task))
    db.execute("""UPDATE tasks SET state='cancelled',outcome='cancelled',revision=3,
                  budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','stopped')
                  WHERE owner_id=? AND space_id=? AND task_id=?""", (*project, task))
    with rejects("invalid inference settlement"):
        db.execute("UPDATE personal_inference SET status='stopped' WHERE owner_id=? AND task_id=?", (owner, task))
    _visible(db, task, "stopped")
    _require(not db.execute("PRAGMA foreign_key_check").fetchall(), "orphaned assignment")


def _approve(db, project, sid, task, run, name, request):
    version = "project_local_v3" if name == "checklist" else "1"
    turn = task if name == "calculate" else run
    db.execute("""INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,
                  turn_id,step,tool_call_id,tool_name,tool_version,request_json,request_hash,
                  policy_revision,idempotency_key,state,privacy_mode,scope_json)
                  SELECT ?,owner_id,space_id,task_id,session_id,?,1,?,?,?,?,?,1,?,'pending_approval',
                         privacy_mode,CASE privacy_mode WHEN 'local_only' THEN '{}' ELSE scope_json END
                  FROM tasks WHERE owner_id=? AND space_id=? AND task_id=? AND session_id=?""",
               (run, turn, run, name, version, _json(request), _sha(task), run, *project, task, sid))
    db.execute("""INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
                  policy_revision,challenge_hash,created_at_ms,expires_at_ms) VALUES(?,?,?,?,?,?,1,?,1,120001)""",
               (*project, run, run, project[0], _sha(task), _sha(run)))
    db.execute("UPDATE approvals SET state='approved',decided_at_ms=2 WHERE execution_id=?", (run,))


def _dispatch(db, run):
    db.execute("UPDATE approvals SET state='consumed',consumed_at_ms=3 WHERE execution_id=?", (run,))
    db.execute("UPDATE tool_journal SET state='dispatched' WHERE execution_id=?", (run,))


def _skill(db, project, sid):
    # Exercise the ledger's original publish constraints; not a claim of
    # application-level /learn provenance or network verification.
    slug, task = _id(db), _id(db)
    run = _sha(task + "publish")
    _root(db, project, sid, task)
    _approve(db, project, sid, task, run, "skill.publish",
             dict(slug=slug, version=1, package_hash=_sha(slug), session=sid))
    db.execute("""INSERT INTO skills(owner_id,space_id,slug,version,package_hash,approval_id,
                  privacy_mode,scope_json) VALUES(?,?,?,1,?,?,'local_only','{}')""",
               (*project, slug, _sha(slug), run))
    db.execute("UPDATE skills SET state='frozen' WHERE approval_id=?", (run,))
    db.execute("UPDATE skills SET state='approved' WHERE approval_id=?", (run,))
    _dispatch(db, run)
    db.execute("UPDATE skills SET state='publishing',publish_id=?,archive_ref=? WHERE approval_id=?",
               (run, f"skills/{slug}/archive/v1/SKILL.md", run))
    db.execute("UPDATE tool_journal SET state='completed',result_json='{}',result_hash=? WHERE execution_id=?",
               (_sha(slug), run))
    db.execute("UPDATE skills SET state='active' WHERE approval_id=?", (run,))
    return dict(kind="skill", id=slug, version=1, digest=_sha(slug), required=True, purpose="review")


def _local(db, project, sid, rejects):
    deps = [_skill(db, project, sid), _skill(db, project, sid)]
    task, assignment = _id(db), _id(db)
    run = _sha(task + "local")
    route = dict(channel="local", meter="local")
    bot = seed(db, *project, _config(route, deps))
    db.execute("INSERT INTO assignment_origin VALUES(?,?,?,?,?)", (*project, task, sid, assignment))
    msg = _root(db, project, sid, task)
    db.execute("INSERT INTO dispatch_gates VALUES(?,?,?,?,'local',1,0,1)", (*project, task, run))
    _approve(db, project, sid, task, run, "checklist", dict(input=msg, action="checklist"))
    db.execute("INSERT INTO session_turns VALUES(?,?,?,1,1,'Test','queued','[]',?)", (*project, sid, task))
    db.execute("INSERT INTO task_runs VALUES(?,?,?,?,1,1,1,?,?,?,1,'Test','')",
               (*project, task, sid, run, msg, _sha(task)))
    db.execute("INSERT INTO execution_routes VALUES(?,'{}','{}',?)", (run, _sha("route")))
    db.execute("""INSERT INTO task_units(execution_id,ordinal,mode,unit,max_calls,state)
                  VALUES(?,1,'work','checklist',1,'queued')""", (run,))
    with rejects("invalid assignment admission"):
        _assignment(db, project, sid, task, assignment, run, bot, route, deps[::-1])
    _assignment(db, project, sid, task, assignment, run, bot, route, deps)
    ordered = db.execute("""SELECT object_id FROM assignment_dependency WHERE assignment_id=?
                            ORDER BY ordinal""", (assignment,)).fetchall()
    _require(ordered == [(item["id"],) for item in deps], "skill order changed")
    _require(not db.execute("SELECT 1 FROM learned_selection WHERE session_id=?", (sid,)).fetchone(),
             "member selection replaced a session preference")
    with rejects("fixed assignment dependency"):
        db.execute("UPDATE assignment_dependency SET ordinal=3 WHERE assignment_id=?", (assignment,))
    with rejects("tool requires current claim"):
        _dispatch(db, run)
    _claim(db, project, assignment)
    with rejects("assignment cannot have children"):
        _child(db, project, task)
    with _undo(db, "withdraw"):
        db.execute("UPDATE skills SET state='archived' WHERE slug=?", (deps[1]["id"],))
        _require(not db.execute("SELECT run_id FROM dispatch_open WHERE run_id=?", (run,)).fetchone(),
                 "archived method remained eligible")
        with rejects("dispatch closed"):
            _dispatch(db, run)
    _dispatch(db, run)
    _require(db.execute("SELECT execution_key FROM assignment_attempt WHERE assignment_id=?",
                        (assignment,)).fetchall() == [(run,)], "tool attempt not linked")
    _require(not db.execute("PRAGMA foreign_key_check").fetchall(), "local assignment orphaned")


def verify(db):
    _isolated(db)
    base = SimpleNamespace(**runpy.run_path(str(Path(__file__).resolve().parents[2] /
                                              "v0.2.1" / "ctsk9" / "constraint_tests.py")))
    refused = 0

    @contextmanager
    def rejects(reason):
        nonlocal refused
        with _undo(db, "bad_assignment"):
            try:
                yield
            except sqlite3.IntegrityError as error:
                _require(reason in str(error), f"expected {reason}, got {error}")
                refused += 1
            else:
                raise AssertionError("unexpected success: " + reason)

    owner, = db.execute("SELECT owner_id FROM personal_home").fetchone()
    with _undo(db, "assignment_cases"):
        a, b, c, sid = (_id(db) for _ in range(4))
        for project in a, b, c:
            base._seed(db, (owner, project), sessions=(sid, _id(db)) if project == a else (_id(db),))
        with _undo(db, "ordinary"):
            task = _id(db)
            base._claim(db, task, sid, legacy=True, project=(owner, a))
            _child(db, (owner, a), task)
            _require(db.execute("SELECT 1 FROM tasks WHERE parent_task_id=?", (task,)).fetchone(),
                     "ordinary root lost child support")
            _require(not db.execute("SELECT * FROM bot_model_status").fetchall(), "ordinary request included")
            with rejects("assignment requires a new local owner root"):
                db.execute("INSERT INTO assignment_origin VALUES(?,?,?,?,?)", (owner, a, task, sid, _id(db)))
        with _undo(db, "single"):
            _model(db, base, (owner, a), b, sid, "single", rejects)
        with _undo(db, "rounds"):
            _model(db, base, (owner, a), b, sid, "rounds", rejects)
        with _undo(db, "local"):
            _local(db, (owner, a), sid, rejects)
    return refused
