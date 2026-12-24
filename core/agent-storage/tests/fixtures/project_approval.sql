-- E15, isolated fixture only. One owner, one workspace, one task, one round.
-- A step has exactly one slot. Events model the first intent and its receipt.
INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,operation_id,origin_device_id)
VALUES ('owner','space','local_only','{}','create','device');
INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
VALUES ('owner','space','session','local_only','{}');
INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,
                  goal,state,acceptance_json,privacy_mode,scope_json)
VALUES ('owner','space','task','session','space','task','Verify fixture','running',
        '{"revision":1,"scope":{},"criteria":[{}]}','local_only','{}');

CREATE TABLE project_plans (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    plan_id TEXT NOT NULL,
    operation_key TEXT NOT NULL,
    plan_digest TEXT NOT NULL,
    acceptance_revision INTEGER NOT NULL,
    execution_epoch INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    PRIMARY KEY(owner_id,space_id,plan_id),
    UNIQUE(owner_id,operation_key),
    UNIQUE(owner_id,plan_digest),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;

CREATE TABLE project_steps (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    plan_id TEXT NOT NULL,
    execution_id TEXT PRIMARY KEY,
    slot TEXT NOT NULL CHECK(slot IN ('authorize','direct','ask')),
    UNIQUE(owner_id,space_id,plan_id,slot),
    FOREIGN KEY(owner_id,space_id,plan_id) REFERENCES project_plans(owner_id,space_id,plan_id),
    FOREIGN KEY(owner_id,space_id,execution_id) REFERENCES tool_journal(owner_id,space_id,execution_id)
) STRICT;

CREATE TABLE project_events (
    execution_id TEXT NOT NULL REFERENCES project_steps(execution_id),
    kind TEXT NOT NULL CHECK(kind IN ('intent','receipt')),
    PRIMARY KEY(execution_id,kind)
) STRICT;

-- A completed plan approval is an extra prerequisite. It never replaces an
-- individual ask. The fixture passes the current generation and clock at CAS.
CREATE VIEW live_steps AS
SELECT j.execution_id, x.slot, p.execution_epoch, p.expires_at_ms
FROM project_steps x
JOIN project_plans p USING(owner_id,space_id,plan_id)
JOIN tool_journal j USING(owner_id,space_id,task_id,execution_id)
JOIN tasks t USING(owner_id,space_id,task_id,session_id,acceptance_revision)
JOIN spaces s USING(owner_id,space_id,policy_revision)
JOIN sessions u USING(owner_id,space_id,session_id,policy_revision)
WHERE s.deleted_at_ms IS NULL AND u.state='open' AND t.state='running'
  AND (x.slot='authorize' OR EXISTS (
    SELECT 1 FROM project_steps a
    JOIN tool_journal grant_row USING(owner_id,space_id,execution_id)
    JOIN project_events e USING(execution_id)
    WHERE a.owner_id=p.owner_id AND a.space_id=p.space_id AND a.plan_id=p.plan_id
      AND grant_row.task_id=p.task_id AND grant_row.result_hash=p.plan_digest
      AND a.slot='authorize' AND grant_row.state='completed' AND e.kind='receipt'
  ));
