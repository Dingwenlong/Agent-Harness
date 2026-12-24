CREATE TRIGGER personal_text_admit BEFORE INSERT ON personal_text
WHEN NEW.grant_revision<>1 OR NOT EXISTS (
    SELECT 1 FROM tasks t JOIN messages m USING(owner_id,space_id,session_id)
    JOIN sessions s USING(owner_id,space_id,session_id) JOIN spaces w USING(owner_id,space_id)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.session_id=NEW.session_id
      AND t.task_id=NEW.task_id AND t.root_task_id=t.task_id AND t.root_space_id=t.space_id
      AND t.parent_task_id IS NULL AND t.revision=1 AND t.acceptance_revision=1
      AND t.state='blocked' AND t.outcome='pending' AND t.submit_hash IS NOT NULL
      AND t.review_json IS NULL AND t.grant_json=json_object('writer_protocol',4) AND t.evidence_json='[]'
      AND EXISTS(SELECT 1 FROM model_access a WHERE a.owner_id=t.owner_id AND a.space_id=t.space_id AND a.session_id=t.session_id)
      AND json_extract(t.budget_json,'$.version')='personal_text_v1'
      AND json_extract(t.budget_json,'$.max_model_attempts')=1
      AND json_extract(t.budget_json,'$.attempts')='{}'
      AND m.message_id=NEW.message_id AND m.role='human' AND m.deleted_at_ms IS NULL
      AND m.revision=1 AND m.plan_json IS NULL AND t.goal=json_extract(m.body_json,'$.text')
      AND t.scope_json=m.scope_json AND json_array_length(t.scope_json,'$.source_refs')=1
      AND json_extract(t.scope_json,'$.source_refs[0].resource_ref')=NEW.message_id
      AND json_extract(t.scope_json,'$.source_refs[0].revision')=m.revision
      AND json_extract(t.scope_json,'$.policy_revision')=NEW.policy_revision
      AND s.state='open' AND s.policy_revision=NEW.policy_revision
      AND w.deleted_at_ms IS NULL AND w.policy_revision=NEW.policy_revision
      AND w.revision=NEW.space_revision AND w.profile_revision=NEW.profile_revision
      AND t.privacy_mode=m.privacy_mode AND t.privacy_mode=s.privacy_mode AND s.privacy_mode=w.privacy_mode
)
BEGIN SELECT RAISE(ABORT,'invalid text root'); END;

CREATE TRIGGER personal_text_fixed BEFORE UPDATE OF owner_id,space_id,session_id,task_id,message_id,
    operation_key,intent_id,projection_ref,projection_version,task_mode,purpose,space_revision,profile_revision,
    profile_digest,policy_revision ON personal_text
BEGIN SELECT RAISE(ABORT,'fixed text receipt'); END;
CREATE TRIGGER personal_text_revoke BEFORE UPDATE OF grant_revision ON personal_text
WHEN OLD.grant_revision<>1 OR NEW.grant_revision<>2
BEGIN SELECT RAISE(ABORT,'irreversible revocation'); END;
CREATE TRIGGER personal_text_keep BEFORE DELETE ON personal_text
BEGIN SELECT RAISE(ABORT,'keep text receipt'); END;

CREATE TRIGGER personal_message_fixed BEFORE UPDATE ON messages
WHEN EXISTS (SELECT 1 FROM personal_text p WHERE p.owner_id=OLD.owner_id
             AND p.space_id=OLD.space_id AND p.message_id=OLD.message_id)
BEGIN SELECT RAISE(ABORT,'frozen text source'); END;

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
