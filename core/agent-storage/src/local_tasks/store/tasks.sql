-- CTSK / 1. Only initialize a new offline task database. This format is
-- intentionally distinct from the personal model vault and Studio.
PRAGMA application_id = 0x4354534b;
PRAGMA user_version = 1;

CREATE TABLE personal_home (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    init_operation_id TEXT NOT NULL,
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;
CREATE TRIGGER personal_home_fixed BEFORE UPDATE ON personal_home
BEGIN SELECT RAISE(ABORT,'immutable home'); END;
CREATE TRIGGER personal_home_keep BEFORE DELETE ON personal_home
BEGIN SELECT RAISE(ABORT,'keep home'); END;

-- The main process generates one stable submission id per draft. Never
-- allow the same intent to be repurposed by changing the destination.
CREATE UNIQUE INDEX local_submission ON tasks(owner_id,task_id);
CREATE UNIQUE INDEX local_session ON sessions(owner_id,space_id);

CREATE VIEW local_spaces AS
SELECT w.owner_id, w.space_id, s.session_id, w.operation_id, w.revision,
       json_extract(w.manifest_json,'$.name') AS name
FROM spaces w JOIN sessions s USING(owner_id,space_id)
WHERE w.deleted_at_ms IS NULL AND w.policy_revision=1 AND w.profile_revision=1
  AND w.revision=1 AND s.state='open' AND s.policy_revision=w.policy_revision
  AND w.privacy_mode='local_only' AND s.privacy_mode=w.privacy_mode
  AND json_extract(s.scope_json,'$.owner_id')=s.owner_id
  AND json_extract(s.scope_json,'$.source_spaces')=json_array(s.space_id);

-- Shared authorized projection for the task center, detail and decision.
-- One task, one v1 input message and one v1 deliverable in this format.
CREATE VIEW local_entries AS
SELECT t.owner_id,t.space_id,t.task_id,t.created_at_ms,t.submit_hash,
       t.scope_json,t.evidence_json,t.evaluation_json,t.grant_json,
       i.body_json AS draft,o.body_json AS candidate,
       json_object('id',t.task_id,'space',t.space_id,
          'mode',json_extract(t.grant_json,'$.task_mode'),
          'action',json_extract(t.grant_json,'$.action'),
          'goal',t.goal,'created',t.created_at_ms,'revision',t.revision,
          'state',t.state,'outcome',t.outcome,'hash',d.sha256) AS summary,
       json_extract(t.acceptance_json,'$.criteria[0].rule.prompt') AS criterion
FROM tasks t
JOIN local_spaces s USING(owner_id,space_id,session_id)
JOIN deliverables d USING(owner_id,space_id,task_id)
JOIN messages i ON i.owner_id=t.owner_id AND i.space_id=t.space_id AND i.session_id=t.session_id
  AND i.turn_id=t.task_id AND i.role='human' AND i.message_id=json_extract(t.grant_json,'$.input')
JOIN messages o ON o.owner_id=t.owner_id AND o.space_id=t.space_id AND o.session_id=t.session_id
  AND o.turn_id=t.task_id AND o.role='assistant' AND o.message_id=t.result_ref
WHERE d.resource_ref=t.result_ref AND d.version=1 AND d.state='ready'
  AND i.deleted_at_ms IS NULL AND o.deleted_at_ms IS NULL AND i.revision=1 AND o.revision=1
  AND t.scope_json=i.scope_json AND t.scope_json=o.scope_json AND t.scope_json=d.scope_json
  AND t.privacy_mode='local_only' AND i.privacy_mode=t.privacy_mode
  AND o.privacy_mode=t.privacy_mode AND d.privacy_mode=t.privacy_mode
  AND t.state='completed' AND t.acceptance_revision=1
  AND t.root_space_id=t.space_id AND t.root_task_id=t.task_id AND t.parent_task_id IS NULL
  AND ((t.outcome='pending' AND t.revision=1 AND t.evaluation_revision=0)
    OR (t.outcome IN ('accepted','rejected') AND t.revision=2 AND t.evaluation_revision=1));
