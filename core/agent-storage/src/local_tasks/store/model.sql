-- CTSK 4 -> 5. One home, one task registry. Historical CTPA identities
-- retain their original hashes and can only be resolved via the sealed binding.
CREATE TABLE model_origin(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner_id TEXT NOT NULL,
    profile_id TEXT NOT NULL,
    init_id TEXT NOT NULL,
    old_file TEXT,
    target_file TEXT NOT NULL,
    legacy_space TEXT,
    legacy_session TEXT,
    CHECK((old_file IS NULL)=(legacy_space IS NULL) AND (legacy_space IS NULL)=(legacy_session IS NULL)),
    FOREIGN KEY(profile_id,legacy_space,legacy_session) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;
CREATE TRIGGER model_origin_fixed BEFORE UPDATE ON model_origin
BEGIN SELECT RAISE(ABORT,'immutable model origin'); END;
CREATE TRIGGER model_origin_keep BEFORE DELETE ON model_origin
BEGIN SELECT RAISE(ABORT,'keep model origin'); END;

-- A positive, native consent applies only to this session and policy generation.
-- Local files, prior messages, task results and journals retain their own scopes.
CREATE TABLE model_access(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    permit TEXT NOT NULL CHECK(length(permit)=64),
    PRIMARY KEY(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES session_heads(owner_id,space_id,session_id)
) STRICT;
DROP VIEW local_spaces;
CREATE VIEW local_spaces AS
SELECT w.owner_id, w.space_id, s.session_id, w.operation_id, w.revision,
       json_extract(w.manifest_json,'$.name') AS name
FROM spaces w JOIN sessions s USING(owner_id,space_id)
WHERE w.deleted_at_ms IS NULL AND w.policy_revision=1 AND w.profile_revision=1
  AND w.revision=1 AND s.state='open' AND s.policy_revision=w.policy_revision
  AND (s.privacy_mode='local_only' OR (w.privacy_mode='sync_to_platform' AND s.privacy_mode='sync_to_platform'))
  AND json_extract(s.scope_json,'$.privacy_mode')=s.privacy_mode
  AND json_extract(s.scope_json,'$.owner_id')=s.owner_id
  AND json_extract(s.scope_json,'$.source_spaces')=json_array(s.space_id);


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
        REFERENCES sessions(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,task_id,session_id)
        REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,message_id)
        REFERENCES messages(owner_id,space_id,message_id)
) STRICT;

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

PRAGMA user_version=5;
