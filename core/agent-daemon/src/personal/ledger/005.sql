-- CTPA 4 -> 5. Execute only inside the first confirmed claim transaction.
-- The receipt binds a single fresh root. Usage lives ONLY in tasks.budget_json.
CREATE TABLE personal_inference (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    task_id TEXT NOT NULL CHECK(length(task_id)=32 AND task_id NOT GLOB '*[^0-9a-f]*'),
    config_revision INTEGER NOT NULL CHECK(config_revision>0),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64 AND request_digest NOT GLOB '*[^0-9a-f]*'),
    model TEXT NOT NULL CHECK(length(model) BETWEEN 1 AND 128),
    scope_json TEXT NOT NULL CHECK(json_valid(scope_json)
        AND json_extract(scope_json,'$.owner_id') IS owner_id
        AND json_extract(scope_json,'$.privacy_mode') IS 'local_only'),
    created_at_ms INTEGER NOT NULL CHECK(created_at_ms>0),
    status TEXT NOT NULL DEFAULT 'running'
        CHECK(status IN ('running','completed','failed','interrupted','stopped')),
    finished_at_ms INTEGER,
    answer TEXT CHECK(length(CAST(answer AS BLOB)) BETWEEN 1 AND 65536),
    error_code TEXT CHECK(length(error_code) BETWEEN 1 AND 64 AND error_code NOT GLOB '*[^A-Z0-9_]*'),
    CHECK((status='running')=(finished_at_ms IS NULL)),
    CHECK((status='completed')=(answer IS NOT NULL)),
    CHECK((status IN ('running','completed'))=(error_code IS NULL)),
    PRIMARY KEY(owner_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES personal_text(owner_id,space_id,task_id)
) STRICT;
CREATE UNIQUE INDEX personal_single_active ON personal_inference(owner_id) WHERE status='running';
CREATE INDEX personal_recent ON personal_inference(owner_id,created_at_ms DESC);

-- Never adopt an old P0-A blocked preview, even on a v5 core.
CREATE TRIGGER personal_inference_admit BEFORE INSERT ON personal_inference
WHEN NEW.status<>'running' OR NOT EXISTS (
    SELECT 1 FROM personal_text p JOIN tasks t USING(owner_id,space_id,task_id)
    WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id AND p.task_id=NEW.task_id
      AND p.grant_revision=1 AND p.operation_key=NEW.task_id AND p.intent_id=NEW.task_id
      AND t.state='blocked' AND t.revision=1 AND t.outcome='pending'
      AND json_extract(t.budget_json,'$.request_digest')=NEW.request_digest
      AND json_extract(t.budget_json,'$.deadline_ms')=NEW.created_at_ms+120000
      AND json_extract(t.budget_json,'$.attempts')='{}')
BEGIN SELECT RAISE(ABORT,'invalid inference root'); END;

CREATE TRIGGER personal_inference_fixed BEFORE UPDATE OF owner_id,space_id,task_id,config_revision,
    request_digest,model,scope_json,created_at_ms ON personal_inference
BEGIN SELECT RAISE(ABORT,'fixed inference binding'); END;
CREATE TRIGGER personal_inference_finish BEFORE UPDATE ON personal_inference
WHEN OLD.status<>'running' OR NEW.status='running' OR (NEW.status='completed' AND NOT EXISTS(
    SELECT 1 FROM personal_text p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
    AND p.task_id=NEW.task_id AND p.grant_revision=1))
BEGIN SELECT RAISE(ABORT,'invalid inference settlement'); END;
CREATE TRIGGER personal_inference_keep BEFORE DELETE ON personal_inference
BEGIN SELECT RAISE(ABORT,'keep inference receipt'); END;

DROP TRIGGER personal_text_blocked;
CREATE TRIGGER personal_text_binding BEFORE UPDATE OF session_id,goal,grant_json,acceptance_revision,
    acceptance_json,privacy_mode,scope_json,created_at_ms,review_json ON tasks
WHEN EXISTS (SELECT 1 FROM personal_text p WHERE p.owner_id=OLD.owner_id
             AND p.space_id=OLD.space_id AND p.task_id=OLD.task_id)
BEGIN SELECT RAISE(ABORT,'frozen text binding'); END;

CREATE TRIGGER personal_text_transition BEFORE UPDATE ON tasks
WHEN EXISTS (SELECT 1 FROM personal_text p WHERE p.owner_id=OLD.owner_id
             AND p.space_id=OLD.space_id AND p.task_id=OLD.task_id)
AND NOT EXISTS (
    SELECT 1 FROM personal_inference i JOIN personal_text p USING(owner_id,space_id,task_id)
    WHERE i.owner_id=OLD.owner_id AND i.space_id=OLD.space_id AND i.task_id=OLD.task_id
      AND NEW.revision=OLD.revision+1
      AND json_remove(NEW.budget_json,'$.attempts')=json_remove(OLD.budget_json,'$.attempts')
      AND (SELECT count(*) FROM json_each(NEW.budget_json,'$.attempts'))=1
      AND json_extract(NEW.budget_json,'$.attempts.'||i.task_id||'.status')=i.status
      AND (
        (OLD.state='blocked' AND i.status='running' AND NEW.state='running'
            AND NEW.evidence_json='[]' AND NEW.result_ref IS NULL AND NEW.evaluation_json IS NULL)
        OR (OLD.state='running' AND NEW.evaluation_json IS NULL AND (
            (i.status='completed' AND NEW.state='needs_review' AND p.grant_revision=1
                AND json_array_length(NEW.evidence_json)=1 AND NEW.result_ref IS NOT NULL)
            OR (i.status IN ('failed','interrupted','stopped') AND NEW.state=CASE i.status
                WHEN 'stopped' THEN 'cancelled' ELSE 'failed' END
                AND NEW.evidence_json='[]' AND NEW.result_ref IS NULL)))
        OR (OLD.state='needs_review' AND i.status='completed' AND NEW.state='completed'
            AND NEW.outcome IN ('accepted','rejected') AND NEW.evaluation_revision=1
            AND NEW.evidence_json=OLD.evidence_json AND NEW.result_ref=OLD.result_ref
            AND NEW.budget_json=OLD.budget_json AND p.grant_revision=1)))
BEGIN SELECT RAISE(ABORT,'invalid text transition'); END;

PRAGMA user_version=5;
