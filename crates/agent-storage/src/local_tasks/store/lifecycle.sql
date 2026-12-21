-- CTSK 3. Only new project runs have a complete lineage. Keep v1/v2 receipts intact.
CREATE TABLE task_runs (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    session_id TEXT NOT NULL, position INTEGER NOT NULL, version INTEGER NOT NULL,
    attempt INTEGER NOT NULL CHECK(attempt BETWEEN 1 AND 4),
    execution_id TEXT NOT NULL UNIQUE, input_ref TEXT NOT NULL, request_hash TEXT NOT NULL,
    policy_revision INTEGER NOT NULL DEFAULT 1 CHECK(policy_revision=1), criterion TEXT NOT NULL, reason TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,task_id,attempt),
    UNIQUE(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,task_id,session_id) REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id,position,version)
        REFERENCES session_turns(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,input_ref) REFERENCES messages(owner_id,space_id,message_id),
    FOREIGN KEY(owner_id,space_id,execution_id,request_hash,policy_revision)
        REFERENCES tool_journal(owner_id,space_id,execution_id,request_hash,policy_revision)
) STRICT;
CREATE TRIGGER run_frozen BEFORE UPDATE ON task_runs BEGIN SELECT RAISE(ABORT,'immutable run'); END;
CREATE TRIGGER run_keep BEFORE DELETE ON task_runs BEGIN SELECT RAISE(ABORT,'immutable run'); END;

CREATE TABLE task_links (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    position INTEGER NOT NULL, version INTEGER NOT NULL, task_id TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,session_id,position,version)
        REFERENCES session_turns(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
CREATE VIEW linked_turns AS SELECT t.*,coalesce(t.task_id,r.task_id,l.task_id) AS bound_task,
    l.task_id IS NOT NULL AS linked
FROM session_turns t LEFT JOIN task_runs r USING(owner_id,space_id,session_id,position,version)
LEFT JOIN task_links l USING(owner_id,space_id,session_id,position,version);

CREATE TABLE task_operations (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    operation_key TEXT NOT NULL, kind TEXT NOT NULL, fingerprint TEXT NOT NULL,
    revision INTEGER NOT NULL, PRIMARY KEY(owner_id,operation_key),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
CREATE TRIGGER operation_frozen BEFORE UPDATE ON task_operations BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;
CREATE TRIGGER operation_keep BEFORE DELETE ON task_operations BEGIN SELECT RAISE(ABORT,'immutable receipt'); END;

-- A pending nested callback is part of the root's unresolved effects, not retry permission.
CREATE VIEW unsettled_roots AS
SELECT DISTINCT t.owner_id,t.root_space_id AS space_id,t.root_task_id AS task_id
FROM tasks t JOIN tool_journal j USING(owner_id,space_id,task_id)
WHERE j.state IN ('dispatched','suspended','needs_review','partial')
   OR (j.parent_execution_id IS NOT NULL AND j.state IN ('planned','pending_approval'));

CREATE VIEW project_status AS
SELECT t.owner_id,t.space_id,t.task_id,t.created_at_ms,t.session_id,t.root_task_id,t.parent_task_id,
    t.grant_json,t.scope_json,t.acceptance_revision,t.revision,t.outcome,t.state,t.submit_hash,
    json_object('space',t.space_id,'id',t.task_id,'goal',t.goal,'mode',json_extract(t.grant_json,'$.task_mode'),
        'action',json_extract(t.grant_json,'$.action'),'created',t.created_at_ms,'revision',t.revision,
        'state',CASE WHEN u.task_id IS NOT NULL THEN 'needs_review'
                     WHEN t.state='queued' AND a.expires_at_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER) THEN 'waiting_approval'
                     ELSE t.state END,
        'outcome',t.outcome,'hash',coalesce(d.sha256,''),'attempt',t.acceptance_revision,
        'root',t.root_task_id,'parent',t.parent_task_id,'reason',json_extract(t.grant_json,'$.reason'),
        'paused',json_extract(t.grant_json,'$.hold') IS NOT NULL,
        'managed',r.attempt IS NOT NULL,'related',json_extract(t.grant_json,'$.related'),
        'planTask',json_extract(t.grant_json,'$.plan_ref') IS NOT NULL) AS summary
FROM tasks t JOIN visible_sessions s USING(owner_id,space_id,session_id)
LEFT JOIN task_runs r ON r.owner_id=t.owner_id AND r.space_id=t.space_id AND r.task_id=t.task_id AND r.attempt=t.acceptance_revision
LEFT JOIN approvals a ON a.execution_id=r.execution_id
LEFT JOIN unsettled_roots u ON u.owner_id=t.owner_id AND u.space_id=t.root_space_id AND u.task_id=t.root_task_id
LEFT JOIN deliverables d ON d.owner_id=t.owner_id AND d.space_id=t.space_id AND d.task_id=t.task_id AND d.resource_ref=t.result_ref AND d.state='ready'
WHERE t.privacy_mode='local_only' AND t.root_space_id=t.space_id
  AND json_extract(t.scope_json,'$.owner_id')=t.owner_id
  AND json_extract(t.scope_json,'$.source_spaces')=json_array(t.space_id)
  AND json_extract(t.grant_json,'$.space_revision')=1 AND json_extract(t.grant_json,'$.policy_revision')=1
  AND json_extract(t.grant_json,'$.action') IN ('checklist','report','review','patch');

CREATE VIEW project_files AS
SELECT e.owner_id,e.space_id,e.task_id,e.created_at_ms,e.candidate,e.draft,e.grant_json,e.scope_json
FROM visible_entries e WHERE NOT EXISTS(SELECT 1 FROM task_runs r
 WHERE r.owner_id=e.owner_id AND r.space_id=e.space_id AND r.task_id=e.task_id)
UNION ALL
SELECT p.owner_id,p.space_id,p.task_id,p.created_at_ms,o.body_json,i.body_json,p.grant_json,p.scope_json
FROM project_status p JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
JOIN messages i ON i.owner_id=p.owner_id AND i.space_id=p.space_id AND i.session_id=p.session_id AND i.message_id=r.input_ref
JOIN tool_journal j ON j.execution_id=r.execution_id AND j.state='completed'
JOIN messages o ON o.owner_id=p.owner_id AND o.space_id=p.space_id AND o.session_id=p.session_id AND o.message_id=j.result_ref
WHERE r.attempt=p.acceptance_revision AND json_extract(p.summary,'$.state')='completed'
  AND i.deleted_at_ms IS NULL AND o.deleted_at_ms IS NULL AND i.scope_json=p.scope_json AND o.scope_json=p.scope_json
  AND i.privacy_mode='local_only' AND o.privacy_mode='local_only' AND json_extract(p.summary,'$.hash')=j.result_hash;
PRAGMA user_version=3;
