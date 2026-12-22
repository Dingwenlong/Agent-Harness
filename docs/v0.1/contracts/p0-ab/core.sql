-- P0-A candidate. Only in a verified private v2 COPY, inside BEGIN IMMEDIATE.
-- The caller checks the exact schema, owner and file binding before executing.
-- CTPA / 4 is independent of both Studio and the disposable G0 project v3.
CREATE TABLE personal_home (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner_id TEXT NOT NULL CHECK(length(owner_id)>0),
    space_id TEXT NOT NULL CHECK(length(space_id)>0),
    session_id TEXT NOT NULL CHECK(length(session_id)>0),
    init_operation_id TEXT NOT NULL CHECK(length(init_operation_id)>0),
    UNIQUE(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;

CREATE TRIGGER personal_home_fixed BEFORE UPDATE ON personal_home
BEGIN SELECT RAISE(ABORT,'fixed personal home'); END;
CREATE TRIGGER personal_home_keep BEFORE DELETE ON personal_home
BEGIN SELECT RAISE(ABORT,'keep personal home'); END;

-- One immutable task.mode.submit receipt per root. No credentials, account,
-- remote quota, prompt or answer in this mapping. The root owns budget_json.
CREATE TABLE personal_text (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    task_id TEXT NOT NULL CHECK(length(task_id)>0),
    message_id TEXT NOT NULL CHECK(length(message_id)>0),
    operation_key TEXT NOT NULL CHECK(length(operation_key)>0),
    intent_id TEXT NOT NULL CHECK(length(intent_id)>0),
    projection_ref TEXT NOT NULL CHECK(length(projection_ref)>0),
    projection_version INTEGER NOT NULL CHECK(projection_version=1),
    task_mode TEXT NOT NULL CHECK(task_mode='work'),
    purpose TEXT NOT NULL CHECK(purpose='space_reasoning'),
    space_revision INTEGER NOT NULL CHECK(space_revision>0),
    profile_revision INTEGER NOT NULL CHECK(profile_revision>0),
    profile_digest TEXT NOT NULL CHECK(length(profile_digest)=64 AND profile_digest NOT GLOB '*[^0-9a-f]*'),
    policy_revision INTEGER NOT NULL CHECK(policy_revision>0),
    grant_revision INTEGER NOT NULL DEFAULT 1 CHECK(grant_revision IN (1,2)),
    PRIMARY KEY(owner_id,space_id,task_id),
    UNIQUE(owner_id,operation_key),
    UNIQUE(owner_id,intent_id),
    UNIQUE(owner_id,projection_ref),
    UNIQUE(owner_id,space_id,message_id),
    FOREIGN KEY(owner_id,space_id,session_id)
        REFERENCES personal_home(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,task_id,session_id)
        REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,message_id)
        REFERENCES messages(owner_id,space_id,message_id)
) STRICT;

CREATE TRIGGER personal_text_admit BEFORE INSERT ON personal_text
WHEN NEW.grant_revision<>1 OR NOT EXISTS (
    SELECT 1 FROM tasks t JOIN messages m USING(owner_id,space_id,session_id)
    JOIN sessions s USING(owner_id,space_id,session_id) JOIN spaces w USING(owner_id,space_id)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.session_id=NEW.session_id
      AND t.task_id=NEW.task_id AND t.root_task_id=t.task_id AND t.root_space_id=t.space_id
      AND t.parent_task_id IS NULL AND t.revision=1 AND t.acceptance_revision=1
      AND t.state='blocked' AND t.outcome='pending' AND t.submit_hash IS NOT NULL
      AND t.review_json IS NULL AND t.grant_json='{}' AND t.evidence_json='[]'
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

-- This contract has no sender or budget writer. Opening those transitions
-- requires a later, explicitly negotiated migration.
CREATE TRIGGER personal_text_blocked BEFORE UPDATE ON tasks
WHEN EXISTS (SELECT 1 FROM personal_text p WHERE p.owner_id=OLD.owner_id
             AND p.space_id=OLD.space_id AND p.task_id=OLD.task_id)
BEGIN SELECT RAISE(ABORT,'frozen text task'); END;
CREATE TRIGGER personal_message_fixed BEFORE UPDATE ON messages
WHEN EXISTS (SELECT 1 FROM personal_text p WHERE p.owner_id=OLD.owner_id
             AND p.space_id=OLD.space_id AND p.message_id=OLD.message_id)
BEGIN SELECT RAISE(ABORT,'frozen text source'); END;

PRAGMA application_id=1129599041;
PRAGMA user_version=4;
