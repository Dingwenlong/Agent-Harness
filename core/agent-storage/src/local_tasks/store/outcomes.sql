-- A logical artifact can have a different producing task for each version.
-- Keep the original deliverable record and the original Run as authorities.
CREATE TABLE artifact_outputs (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, deliverable_id TEXT NOT NULL, version INTEGER NOT NULL,
    task_id TEXT NOT NULL, attempt INTEGER NOT NULL, task_revision INTEGER NOT NULL CHECK(task_revision>0),
    slot TEXT NOT NULL CHECK(slot IN ('main','report')), candidate_digest TEXT NOT NULL CHECK(length(candidate_digest)=64),
    PRIMARY KEY(owner_id,space_id,deliverable_id,version),
    UNIQUE(owner_id,space_id,task_id,attempt,slot),
    FOREIGN KEY(owner_id,space_id,deliverable_id,version)
        REFERENCES deliverables(owner_id,space_id,deliverable_id,version),
    FOREIGN KEY(owner_id,space_id,task_id,attempt)
        REFERENCES task_runs(owner_id,space_id,task_id,attempt)
) STRICT;
CREATE TRIGGER output_frozen BEFORE UPDATE ON artifact_outputs BEGIN SELECT RAISE(ABORT,'immutable output'); END;
CREATE TRIGGER output_keep BEFORE DELETE ON artifact_outputs BEGIN SELECT RAISE(ABORT,'immutable output'); END;

-- The legacy local_entries view only covers pending, accepted and rejected
-- results. Keep the withdrawn receipt visible in both task and file history
-- without weakening the legacy checks or reopening the one-shot channel.
CREATE VIEW withdrawn_plan_entries AS
SELECT p.owner_id,p.space_id,p.task_id,p.created_at_ms,p.submit_hash,p.scope_json,t.evidence_json,
    p.grant_json,i.body_json AS draft,o.body_json AS candidate,p.summary,
    json_extract(t.acceptance_json,'$.criteria[0].rule.prompt') AS criterion
FROM project_status p JOIN tasks t USING(owner_id,space_id,task_id)
JOIN deliverables d USING(owner_id,space_id,task_id)
JOIN messages i ON i.owner_id=t.owner_id AND i.space_id=t.space_id AND i.session_id=t.session_id
    AND i.message_id=json_extract(t.grant_json,'$.input') AND i.turn_id=t.task_id
JOIN messages o ON o.owner_id=t.owner_id AND o.space_id=t.space_id AND o.session_id=t.session_id
    AND o.message_id=t.result_ref AND o.turn_id=t.task_id
WHERE t.state='completed' AND t.outcome='inconclusive' AND t.revision=3
    AND t.acceptance_revision=1 AND t.evaluation_revision=2 AND t.root_task_id=t.task_id AND t.parent_task_id IS NULL
    AND d.resource_ref=t.result_ref AND d.version=1 AND d.state='ready' AND d.scope_json=t.scope_json
    AND d.privacy_mode=t.privacy_mode AND json_extract(t.grant_json,'$.plan_ref') IS NOT NULL
    AND json_extract(i.body_json,'$.policy') IS NOT NULL AND i.scope_json=t.scope_json AND o.scope_json=t.scope_json
    AND i.privacy_mode='local_only' AND o.privacy_mode='local_only' AND i.revision=1 AND o.revision=1
    AND i.deleted_at_ms IS NULL AND o.deleted_at_ms IS NULL AND i.role='human' AND o.role='assistant'
    AND EXISTS (SELECT 1 FROM feedback_events f JOIN feedback_events original
        ON original.owner_id=f.owner_id AND original.space_id=f.space_id AND original.task_id=f.task_id
        AND original.event_id=json_extract(f.payload_json,'$.retracts_event_id')
        AND original.event_type='task.review' AND original.scope_json=t.scope_json AND original.privacy_mode='local_only'
        AND json_extract(original.payload_json,'$.outcome')='accepted'
        WHERE f.owner_id=t.owner_id AND f.space_id=t.space_id AND f.task_id=t.task_id
        AND f.scope_json=t.scope_json AND f.privacy_mode='local_only' AND f.event_type='task.review.retract'
        AND json_extract(f.payload_json,'$.evaluation_revision')=t.evaluation_revision);

-- A reference conveys read access to this snapshot for a single local purpose,
-- never the source task's execution or approval. The renderer cannot write it.
CREATE TABLE artifact_inputs (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 0 AND 7), purpose TEXT NOT NULL CHECK(purpose IN ('input','revise')),
    producer TEXT NOT NULL CHECK(producer<>task_id), acceptance_revision INTEGER NOT NULL, decision INTEGER NOT NULL,
    deliverable_id TEXT NOT NULL, version INTEGER NOT NULL, sha256 TEXT NOT NULL,
    proof TEXT NOT NULL CHECK(length(proof)=64),
    PRIMARY KEY(owner_id,space_id,task_id,ordinal),
    UNIQUE(owner_id,space_id,task_id,deliverable_id,version),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,producer) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,deliverable_id,version)
        REFERENCES deliverables(owner_id,space_id,deliverable_id,version)
) STRICT;
CREATE INDEX artifact_dependents ON artifact_inputs(owner_id,space_id,producer);
CREATE TRIGGER input_frozen BEFORE UPDATE ON artifact_inputs BEGIN SELECT RAISE(ABORT,'immutable input'); END;
CREATE TRIGGER input_keep BEFORE DELETE ON artifact_inputs BEGIN SELECT RAISE(ABORT,'immutable input'); END;
CREATE TRIGGER input_acyclic BEFORE INSERT ON artifact_inputs
WHEN EXISTS(
    WITH RECURSIVE upstream(id) AS (
        SELECT NEW.producer UNION
        SELECT i.producer FROM upstream u JOIN artifact_inputs i ON i.task_id=u.id
         WHERE i.owner_id=NEW.owner_id AND i.space_id=NEW.space_id
    ) SELECT 1 FROM upstream WHERE id=NEW.task_id
) BEGIN SELECT RAISE(ABORT,'circular artifact dependency'); END;

-- Candidates remain auditable. Only the active projection may contribute to learning.
-- This view resolves local references. Recheck any live Studio permissions via
-- outcomes::read before consuming a candidate, just as for an artifact handoff.
CREATE VIEW active_artifact_evidence AS
WITH RECURSIVE blocked(owner_id,space_id,task_id) AS (
    SELECT i.owner_id,i.space_id,i.task_id FROM artifact_inputs i
    WHERE NOT EXISTS (
        SELECT 1 FROM project_status p JOIN tasks t USING(owner_id,space_id,task_id)
        JOIN deliverables d USING(owner_id,space_id,task_id)
        WHERE p.owner_id=i.owner_id AND p.space_id=i.space_id AND p.task_id=i.producer
          AND p.outcome='accepted' AND p.acceptance_revision=i.acceptance_revision
          AND t.evaluation_revision=i.decision AND d.deliverable_id=i.deliverable_id
          AND d.version=i.version AND d.sha256=i.sha256 AND d.state='ready'
          AND d.privacy_mode='local_only' AND d.scope_json=t.scope_json
    )
    UNION
    SELECT i.owner_id,i.space_id,i.task_id FROM artifact_inputs i
    JOIN blocked b ON b.owner_id=i.owner_id AND b.space_id=i.space_id AND b.task_id=i.producer
)
SELECT c.* FROM evidence_candidates c JOIN feedback_events f
    ON f.owner_id=c.owner_id AND f.space_id=c.space_id AND f.event_id=c.source_event_id
JOIN project_status p ON p.owner_id=c.owner_id AND p.space_id=c.space_id AND p.task_id=f.task_id
JOIN deliverables d ON d.owner_id=p.owner_id AND d.space_id=p.space_id AND d.task_id=p.task_id
    AND d.resource_ref=c.target_ref AND d.state='ready' AND d.privacy_mode='local_only'
WHERE c.signal='verified_use' AND f.event_type='task.review'
    AND c.privacy_mode='local_only' AND f.privacy_mode='local_only'
    AND c.scope_json=d.scope_json AND f.scope_json=p.scope_json AND d.scope_json=p.scope_json
    AND json_extract(f.payload_json,'$.outcome')='accepted' AND p.outcome='accepted'
    AND p.acceptance_revision=json_extract(f.payload_json,'$.acceptance_revision')
    AND NOT EXISTS(SELECT 1 FROM blocked b
        WHERE b.owner_id=p.owner_id AND b.space_id=p.space_id AND b.task_id=p.task_id)
    AND NOT EXISTS(SELECT 1 FROM feedback_events x
        WHERE x.owner_id=f.owner_id AND x.space_id=f.space_id AND x.task_id=f.task_id
        AND x.event_type='task.review.retract' AND json_extract(x.payload_json,'$.retracts_event_id')=f.event_id);
