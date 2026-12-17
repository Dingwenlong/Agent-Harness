-- v2 -> v3, explicitly opted-in, disposable G0 copies only. The caller
-- verifies identity, schema and version inside the same IMMEDIATE transaction.
CREATE TABLE project_plans (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    session_id TEXT NOT NULL, actor_id TEXT NOT NULL,
    plan_id TEXT NOT NULL, plan_digest TEXT NOT NULL,
    operation_kind TEXT NOT NULL CHECK(operation_kind='project.submit'),
    operation_key TEXT NOT NULL, request_digest TEXT NOT NULL,
    binding_digest TEXT NOT NULL, task_revision INTEGER NOT NULL CHECK(task_revision>0),
    acceptance_revision INTEGER NOT NULL CHECK(acceptance_revision>0),
    policy_revision INTEGER NOT NULL CHECK(policy_revision>0),
    execution_epoch INTEGER NOT NULL CHECK(execution_epoch>0),
    round INTEGER NOT NULL CHECK(round>0),
    actions_json TEXT NOT NULL CHECK(json_type(actions_json)='array' AND json_array_length(actions_json)>0),
    expires_at_ms INTEGER NOT NULL, budget_ms INTEGER NOT NULL CHECK(budget_ms>0),
    revision_cursor INTEGER NOT NULL CHECK(revision_cursor>=task_revision),
    state TEXT NOT NULL DEFAULT 'active' CHECK(state IN
        ('active','completed','failed','denied','cancelled','invalidated','expired')),
    PRIMARY KEY(owner_id,space_id,plan_id),
    UNIQUE(owner_id,operation_kind,operation_key),
    UNIQUE(owner_id,plan_digest),
    FOREIGN KEY(owner_id,space_id,task_id,session_id)
        REFERENCES tasks(owner_id,space_id,task_id,session_id)
) STRICT;
CREATE UNIQUE INDEX project_active ON project_plans(owner_id,space_id,task_id) WHERE state='active';
CREATE TRIGGER project_plan_guard BEFORE UPDATE ON project_plans
WHEN OLD.state<>'active' OR NEW.revision_cursor<>OLD.revision_cursor+1
BEGIN SELECT RAISE(ABORT,'closed or stale project plan'); END;
CREATE TRIGGER project_plan_frozen BEFORE UPDATE OF owner_id,space_id,task_id,session_id,
    actor_id,plan_id,plan_digest,operation_kind,operation_key,request_digest,binding_digest,
    task_revision,acceptance_revision,policy_revision,execution_epoch,round,actions_json,
    expires_at_ms,budget_ms ON project_plans
BEGIN SELECT RAISE(ABORT,'immutable project plan'); END;
CREATE TRIGGER project_plan_keep BEFORE DELETE ON project_plans
BEGIN SELECT RAISE(ABORT,'keep project plan'); END;

-- Frozen action keys encode round, side, stage, unit and attempt. Each key
-- occurs once in the kernel's ordered manifest. Slot zero is project.authorize.
CREATE TABLE project_steps (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    plan_id TEXT NOT NULL, execution_id TEXT NOT NULL,
    slot INTEGER NOT NULL CHECK(slot>=0),
    action_key TEXT NOT NULL,
    ask INTEGER NOT NULL CHECK(ask IN (0,1)),
    reserve_ms INTEGER NOT NULL CHECK(reserve_ms>=0),
    CHECK((slot=0 AND ask=1 AND reserve_ms=0) OR (slot>0 AND reserve_ms>0)),
    PRIMARY KEY(owner_id,space_id,execution_id),
    UNIQUE(owner_id,action_key),
    UNIQUE(owner_id,space_id,plan_id,slot),
    FOREIGN KEY(owner_id,space_id,plan_id) REFERENCES project_plans(owner_id,space_id,plan_id),
    FOREIGN KEY(owner_id,space_id,execution_id) REFERENCES tool_journal(owner_id,space_id,execution_id)
) STRICT;
CREATE TRIGGER project_step_bind BEFORE INSERT ON project_steps
WHEN NOT EXISTS (
    SELECT 1 FROM project_plans p JOIN tool_journal j USING(owner_id,space_id,task_id,session_id,policy_revision)
    WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id AND p.plan_id=NEW.plan_id
      AND p.state='active' AND j.execution_id=NEW.execution_id AND j.state='planned'
      AND j.parent_execution_id IS NULL AND j.idempotency_key=NEW.action_key
      AND ((NEW.slot=0 AND j.tool_name='project.authorize') OR
           (NEW.slot>0 AND json_extract(p.actions_json,'$['||(NEW.slot-1)||']')=NEW.action_key
            AND j.tool_name IN ('dependency.prepare','project.build','project.case','project.diff')))
)
BEGIN SELECT RAISE(ABORT,'invalid project step binding'); END;
CREATE TRIGGER project_step_frozen BEFORE UPDATE ON project_steps
BEGIN SELECT RAISE(ABORT,'immutable project step'); END;
CREATE TRIGGER project_step_keep BEFORE DELETE ON project_steps
BEGIN SELECT RAISE(ABORT,'keep project step'); END;

-- A single root intent (0) and an optional effective-resource observation (1)
-- suffice for the offline adapter. The T5 receipt closes the root intent.
CREATE TABLE project_events (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, execution_id TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK(generation>0),
    ordinal INTEGER NOT NULL CHECK(ordinal IN (0,1)),
    kind TEXT NOT NULL CHECK(kind IN ('intent','receipt')),
    digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    used_ms INTEGER NOT NULL CHECK(used_ms>=0 AND ((kind='receipt' AND ordinal=0) OR used_ms=0)),
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY(owner_id,space_id,execution_id,generation,ordinal,kind),
    FOREIGN KEY(owner_id,space_id,execution_id)
        REFERENCES project_steps(owner_id,space_id,execution_id)
) STRICT;
CREATE TRIGGER project_event_order BEFORE INSERT ON project_events
WHEN NOT EXISTS (
    SELECT 1 FROM project_steps x JOIN project_plans p USING(owner_id,space_id,plan_id)
    JOIN tool_journal j USING(owner_id,space_id,execution_id)
    WHERE x.owner_id=NEW.owner_id AND x.space_id=NEW.space_id AND x.execution_id=NEW.execution_id
      AND p.execution_epoch=NEW.generation AND NEW.used_ms<=x.reserve_ms
      AND (j.state='dispatched' OR (j.state='needs_review' AND NEW.kind='receipt' AND NEW.ordinal=0))
) OR ((NEW.kind='receipt' OR NEW.ordinal>0) AND NOT EXISTS (
    SELECT 1 FROM project_events WHERE execution_id=NEW.execution_id AND generation=NEW.generation
      AND ordinal=CASE WHEN NEW.kind='receipt' THEN NEW.ordinal ELSE 0 END AND kind='intent'
))
BEGIN SELECT RAISE(ABORT,'project intent missing or stale'); END;
CREATE TRIGGER project_event_frozen BEFORE UPDATE ON project_events
BEGIN SELECT RAISE(ABORT,'append only project events'); END;
CREATE TRIGGER project_event_keep BEFORE DELETE ON project_events
BEGIN SELECT RAISE(ABORT,'append only project events'); END;

CREATE VIEW project_status AS
SELECT x.*,j.task_id,j.tool_name,j.request_hash,j.state,j.result_hash,
       a.state AS approval,a.expires_at_ms AS approval_deadline,
       i.digest AS intent_digest,r.digest AS receipt_digest,coalesce(r.used_ms,0) AS used_ms,
       CASE WHEN j.state IN ('dispatched','needs_review') THEN x.reserve_ms ELSE 0 END AS reserved_ms
FROM project_steps x JOIN tool_journal j USING(owner_id,space_id,execution_id)
LEFT JOIN approvals a USING(owner_id,space_id,execution_id)
LEFT JOIN project_events i ON i.execution_id=x.execution_id AND i.ordinal=0 AND i.kind='intent'
LEFT JOIN project_events r ON r.execution_id=x.execution_id AND r.ordinal=0 AND r.kind='receipt';
PRAGMA user_version=3;
