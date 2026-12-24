-- Phase 1 · 仅初始化空库。执行及恢复约束见 storage.md。
PRAGMA foreign_keys = ON;
PRAGMA recursive_triggers = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
BEGIN IMMEDIATE;

CREATE TABLE spaces (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    manifest_json TEXT NOT NULL CHECK (json_valid(manifest_json) AND json_type(manifest_json)='object'),
    policy_revision INTEGER NOT NULL DEFAULT 1 CHECK (policy_revision > 0),
    profile_revision INTEGER NOT NULL DEFAULT 0 CHECK (profile_revision >= 0),
    head_seq INTEGER NOT NULL DEFAULT 0,
    trimmed_through INTEGER NOT NULL DEFAULT 0 CHECK (trimmed_through BETWEEN 0 AND head_seq),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    base_revision INTEGER CHECK (base_revision > 0),
    operation_id TEXT NOT NULL,
    origin_device_id TEXT NOT NULL,
    deleted_at_ms INTEGER,
    UNIQUE (owner_id, operation_id),
    PRIMARY KEY (owner_id,space_id)
) STRICT;

CREATE TABLE sessions (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    permission_ceiling_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(permission_ceiling_json)),
    policy_revision INTEGER NOT NULL DEFAULT 1 CHECK (policy_revision > 0),
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open','closed','archived')),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,session_id),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;

CREATE TABLE messages (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 1),
    role TEXT NOT NULL CHECK (role IN ('human','assistant','tool','system')),
    body_json TEXT NOT NULL CHECK (json_valid(body_json)),
    plan_json TEXT CHECK (json_valid(plan_json) AND json_type(plan_json)='array' OR plan_json IS NULL),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    base_revision INTEGER CHECK (base_revision > 0),
    operation_id TEXT NOT NULL,
    origin_device_id TEXT NOT NULL,
    deleted_at_ms INTEGER,
    UNIQUE (owner_id, operation_id),
    PRIMARY KEY (owner_id,space_id,message_id),
    UNIQUE (owner_id,space_id,session_id,ordinal),
    FOREIGN KEY (owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;

CREATE TABLE context_compactions (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    compaction_id TEXT NOT NULL,
    first_ordinal INTEGER NOT NULL CHECK (first_ordinal >= 1),
    last_ordinal INTEGER NOT NULL CHECK (last_ordinal >= first_ordinal),
    context_hash TEXT NOT NULL CHECK (length(context_hash)=64 AND context_hash NOT GLOB '*[^0-9a-f]*'),
    body_json TEXT NOT NULL CHECK (json_valid(body_json)),
    invalidated_at_ms INTEGER,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,compaction_id),
    FOREIGN KEY (owner_id,space_id,session_id,first_ordinal)
        REFERENCES messages(owner_id,space_id,session_id,ordinal),
    FOREIGN KEY (owner_id,space_id,session_id,last_ordinal)
        REFERENCES messages(owner_id,space_id,session_id,ordinal)
) STRICT;

-- 跨线任务只继承同一 owner 的根与父身份，读取权限仍由服务端验证。
CREATE TABLE tasks (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    root_space_id TEXT NOT NULL,
    root_task_id TEXT NOT NULL,
    parent_space_id TEXT,
    parent_task_id TEXT,
    session_id TEXT,
    submit_hash TEXT CHECK (length(submit_hash)=64 AND submit_hash NOT GLOB '*[^0-9a-f]*'),
    goal TEXT NOT NULL CHECK (length(trim(goal)) > 0),
    grant_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(grant_json) AND json_type(grant_json)='object'),
    state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN
        ('queued','running','waiting_approval','blocked','needs_review','completed','failed','cancelled')),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    result_ref TEXT,
    acceptance_revision INTEGER NOT NULL DEFAULT 1 CHECK (acceptance_revision > 0),
    acceptance_json TEXT NOT NULL CHECK (json_valid(acceptance_json) AND json_type(acceptance_json)='object'),
    evidence_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(evidence_json) AND json_type(evidence_json)='array'),
    evaluation_revision INTEGER NOT NULL DEFAULT 0 CHECK (evaluation_revision >= 0),
    evaluation_json TEXT CHECK (evaluation_json IS NULL OR
        (json_valid(evaluation_json) AND json_type(evaluation_json)='object')),
    outcome TEXT NOT NULL DEFAULT 'pending' CHECK (outcome IN
        ('pending','accepted','partial','rejected','inconclusive','cancelled')),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,task_id),
    UNIQUE (owner_id,space_id,task_id,session_id),
    UNIQUE (owner_id,space_id,task_id,root_space_id,root_task_id),
    CHECK ((parent_space_id IS NULL AND parent_task_id IS NULL
            AND root_space_id=space_id AND root_task_id=task_id)
        OR (parent_space_id IS NOT NULL AND parent_task_id IS NOT NULL
            AND (parent_space_id<>space_id OR parent_task_id<>task_id)
            AND (root_space_id<>space_id OR root_task_id<>task_id))),
    CHECK (json_type(acceptance_json,'$.revision') IS 'integer'
        AND json_extract(acceptance_json,'$.revision') IS acceptance_revision
        AND json_type(acceptance_json,'$.scope') IS 'object'
        AND json_type(acceptance_json,'$.criteria') IS 'array'
        AND json_array_length(acceptance_json,'$.criteria')>0),
    CHECK (evaluation_json IS NULL OR (
        json_extract(evaluation_json,'$.task_id') IS task_id
        AND json_extract(evaluation_json,'$.acceptance_revision') IS acceptance_revision
        AND json_extract(evaluation_json,'$.evaluation_revision') IS evaluation_revision
        AND evaluation_revision>0
        AND json_extract(evaluation_json,'$.outcome') IS outcome
        AND json_type(evaluation_json,'$.checks') IS 'array'
        AND json_type(evaluation_json,'$.scope') IS 'object'
        AND json_type(evaluation_json,'$.evaluated_at_ms') IS 'integer'
        AND json_type(evaluation_json,'$.evidence_digest') IS 'text')),
    CHECK (outcome IN ('pending','cancelled') OR evaluation_json IS NOT NULL),
    CHECK (state IN ('completed','failed','cancelled') OR outcome='pending'),
    CHECK ((state='cancelled')=(outcome='cancelled')),
    CHECK (outcome<>'accepted' OR (state='completed' AND evaluation_revision>0
        AND evaluation_json IS NOT NULL AND json_array_length(evidence_json)>0
        AND json_array_length(evaluation_json,'$.checks')>0)),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY (owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id),
    FOREIGN KEY (owner_id,root_space_id,root_task_id) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY (owner_id,parent_space_id,parent_task_id,root_space_id,root_task_id)
        REFERENCES tasks(owner_id,space_id,task_id,root_space_id,root_task_id)
) STRICT;
CREATE INDEX tasks_queue ON tasks(owner_id,space_id,state,created_at_ms);
CREATE INDEX tasks_children ON tasks(owner_id,parent_space_id,parent_task_id);

CREATE TRIGGER task_no_reparent BEFORE UPDATE OF owner_id,space_id,task_id,submit_hash,root_task_id,
    root_space_id,parent_task_id,parent_space_id ON tasks
BEGIN
    SELECT RAISE(ABORT,'immutable task lineage');
END;

CREATE TRIGGER task_evidence_append BEFORE UPDATE OF evidence_json ON tasks
WHEN json_array_length(NEW.evidence_json)<json_array_length(OLD.evidence_json) OR EXISTS (
    SELECT 1 FROM json_each(OLD.evidence_json) AS prior
    WHERE prior.value IS NOT json_extract(NEW.evidence_json,'$[' || prior.key || ']')
)
BEGIN
    SELECT RAISE(ABORT,'existing evidence changed');
END;

CREATE TRIGGER task_revision_guard BEFORE UPDATE ON tasks
WHEN (NEW.acceptance_revision=OLD.acceptance_revision AND
        (NEW.acceptance_json IS NOT OLD.acceptance_json OR NEW.goal IS NOT OLD.goal))
  OR (NEW.acceptance_revision<>OLD.acceptance_revision AND
        (NEW.acceptance_revision<>OLD.acceptance_revision+1 OR NEW.outcome<>'pending'
         OR NEW.evaluation_json IS NOT NULL OR NEW.evaluation_revision<>OLD.evaluation_revision
         OR OLD.outcome IN ('accepted','cancelled') OR OLD.state='cancelled'))
  OR (NEW.evaluation_json IS NOT OLD.evaluation_json AND NEW.evaluation_json IS NOT NULL AND
        NEW.evaluation_revision<>OLD.evaluation_revision+1)
  OR ((NEW.evaluation_json IS OLD.evaluation_json OR NEW.evaluation_json IS NULL)
        AND NEW.evaluation_revision<>OLD.evaluation_revision)
  OR (NEW.evidence_json IS NOT OLD.evidence_json AND OLD.evaluation_json IS NOT NULL
        AND NEW.evaluation_json IS OLD.evaluation_json)
BEGIN
    SELECT RAISE(ABORT,'invalid acceptance or evaluation revision');
END;

CREATE TABLE tool_journal (
    execution_id TEXT NOT NULL PRIMARY KEY,
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    turn_id TEXT NOT NULL,
    step INTEGER NOT NULL CHECK (step >= 1),
    tool_call_id TEXT,
    parent_execution_id TEXT,
    call_ordinal INTEGER,
    tool_name TEXT NOT NULL,
    tool_version TEXT NOT NULL,
    request_json TEXT NOT NULL CHECK (json_valid(request_json) AND json_type(request_json)='object'),
    target_refs_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(target_refs_json) AND json_type(target_refs_json)='array'),
    request_hash TEXT NOT NULL CHECK (length(request_hash)=64 AND request_hash NOT GLOB '*[^0-9a-f]*'),
    policy_revision INTEGER NOT NULL CHECK (policy_revision > 0),
    idempotency_key TEXT NOT NULL,
    script_ref TEXT,
    script_hash TEXT CHECK (length(script_hash)=64 AND script_hash NOT GLOB '*[^0-9a-f]*'),
    vm_version TEXT,
    toolset_version TEXT,
    state TEXT NOT NULL DEFAULT 'planned' CHECK (state IN
        ('planned','pending_approval','dispatched','suspended','completed','partial',
         'denied','expired','interrupted','needs_review','failed','cancelled')),
    result_ref TEXT,
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    result_hash TEXT CHECK (length(result_hash)=64 AND result_hash NOT GLOB '*[^0-9a-f]*'),
    review_json TEXT CHECK (review_json IS NULL OR json_valid(review_json)),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    UNIQUE (owner_id,space_id,execution_id),
    UNIQUE (owner_id,space_id,execution_id,request_hash,policy_revision),
    UNIQUE (owner_id,idempotency_key),
    CHECK ((parent_execution_id IS NULL AND call_ordinal IS NULL AND tool_call_id IS NOT NULL)
        OR (parent_execution_id IS NOT NULL AND call_ordinal IS NOT NULL AND call_ordinal>=1
            AND tool_call_id IS NULL AND parent_execution_id<>execution_id)),
    CHECK ((tool_name='run_code' AND parent_execution_id IS NULL AND script_ref IS NOT NULL
            AND script_hash IS NOT NULL AND vm_version IS NOT NULL AND toolset_version IS NOT NULL)
        OR (tool_name<>'run_code' AND script_ref IS NULL AND script_hash IS NULL
            AND vm_version IS NULL AND toolset_version IS NULL)),
    CHECK (state NOT IN ('completed','partial') OR
        ((result_ref IS NOT NULL)<>(result_json IS NOT NULL) AND result_hash IS NOT NULL)),
    FOREIGN KEY (owner_id,space_id,task_id,session_id)
        REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY (owner_id,space_id,parent_execution_id)
        REFERENCES tool_journal(owner_id,space_id,execution_id)
) STRICT;
CREATE UNIQUE INDEX journal_root ON tool_journal(owner_id,space_id,session_id,turn_id,step,tool_call_id)
    WHERE parent_execution_id IS NULL;
CREATE UNIQUE INDEX journal_callback ON tool_journal(parent_execution_id,call_ordinal)
    WHERE parent_execution_id IS NOT NULL;
CREATE INDEX journal_recovery ON tool_journal(owner_id,space_id,state,task_id);

CREATE TRIGGER journal_valid_parent BEFORE INSERT ON tool_journal
WHEN NEW.parent_execution_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM tool_journal AS p
    WHERE p.execution_id=NEW.parent_execution_id AND p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
      AND p.task_id=NEW.task_id AND p.session_id=NEW.session_id AND p.turn_id=NEW.turn_id AND p.step=NEW.step
      AND p.tool_name='run_code' AND p.state='dispatched'
      AND (p.privacy_mode='sync_to_platform' OR NEW.privacy_mode='local_only')
)
BEGIN
    SELECT RAISE(ABORT,'invalid or inactive PTC parent');
END;

CREATE TRIGGER journal_frozen BEFORE UPDATE OF execution_id,owner_id,space_id,task_id,session_id,
    turn_id,step,tool_call_id,parent_execution_id,call_ordinal,tool_name,tool_version,request_json,
    request_hash,target_refs_json,policy_revision,idempotency_key,script_ref,script_hash,vm_version,toolset_version ON tool_journal
BEGIN
    SELECT RAISE(ABORT,'frozen tool request');
END;
CREATE TRIGGER journal_no_replay BEFORE UPDATE OF state ON tool_journal
WHEN OLD.state<>NEW.state AND NOT (
    (OLD.state='planned' AND NEW.state IN ('pending_approval','denied','dispatched','cancelled','failed'))
    OR (OLD.state='pending_approval' AND NEW.state IN ('dispatched','denied','expired','cancelled'))
    OR (OLD.state='dispatched' AND NEW.state IN
        ('completed','partial','suspended','interrupted','needs_review','failed','cancelled'))
    OR (OLD.state='suspended' AND NEW.state IN ('partial','interrupted','needs_review','cancelled'))
    OR (OLD.state='needs_review' AND NEW.review_json IS NOT NULL
        AND NEW.state IN ('completed','partial','interrupted','failed','cancelled'))
)
BEGIN
    SELECT RAISE(ABORT,'invalid journal transition');
END;

CREATE TRIGGER journal_terminal BEFORE UPDATE ON tool_journal
WHEN OLD.state IN ('completed','partial','failed','denied','expired','cancelled','interrupted')
BEGIN
    SELECT RAISE(ABORT,'immutable execution outcome');
END;

CREATE TABLE approvals (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    approval_id TEXT NOT NULL,
    execution_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    request_hash TEXT NOT NULL,
    policy_revision INTEGER NOT NULL,
    challenge_hash TEXT NOT NULL CHECK (length(challenge_hash)=64 AND challenge_hash NOT GLOB '*[^0-9a-f]*'),
    state TEXT NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending','approved','consumed','denied','expired','invalidated')),
    created_at_ms INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL CHECK (expires_at_ms>created_at_ms),
    decided_at_ms INTEGER,
    consumed_at_ms INTEGER,
    PRIMARY KEY (owner_id,space_id,approval_id),
    UNIQUE (execution_id),
    UNIQUE (owner_id,challenge_hash),
    CHECK (state NOT IN ('approved','denied','consumed') OR
        (decided_at_ms IS NOT NULL AND decided_at_ms>=created_at_ms AND decided_at_ms<expires_at_ms)),
    CHECK ((state='consumed' AND consumed_at_ms IS NOT NULL
            AND consumed_at_ms>=decided_at_ms AND consumed_at_ms<expires_at_ms)
        OR (state<>'consumed' AND consumed_at_ms IS NULL)),
    FOREIGN KEY (owner_id,space_id,execution_id,request_hash,policy_revision)
        REFERENCES tool_journal(owner_id,space_id,execution_id,request_hash,policy_revision)
) STRICT;
CREATE INDEX approvals_open ON approvals(owner_id,space_id,state,expires_at_ms);

CREATE TRIGGER approval_initial BEFORE INSERT ON approvals
WHEN NEW.state<>'pending' OR NOT EXISTS (
    SELECT 1 FROM tool_journal WHERE execution_id=NEW.execution_id AND state='pending_approval'
)
BEGIN
    SELECT RAISE(ABORT,'approval requires a pending action');
END;
CREATE TRIGGER approval_frozen BEFORE UPDATE OF owner_id,space_id,approval_id,execution_id,actor_id,
    request_hash,policy_revision,challenge_hash,created_at_ms,expires_at_ms ON approvals
BEGIN
    SELECT RAISE(ABORT,'frozen approval');
END;
CREATE TRIGGER approval_transition BEFORE UPDATE ON approvals
WHEN NOT (
    (OLD.state='pending' AND NEW.state IN ('approved','denied','expired','invalidated'))
    OR (OLD.state='approved' AND NEW.state IN ('consumed','expired','invalidated')
        AND OLD.decided_at_ms IS NEW.decided_at_ms)
)
BEGIN
    SELECT RAISE(ABORT,'invalid approval transition');
END;
CREATE TRIGGER approval_check_policy BEFORE UPDATE OF state ON approvals
WHEN NEW.state IN ('approved','consumed') AND NOT EXISTS (
    SELECT 1 FROM tool_journal AS j JOIN spaces AS s USING(owner_id,space_id)
    WHERE j.execution_id=NEW.execution_id AND j.state='pending_approval'
        AND s.policy_revision=NEW.policy_revision AND s.deleted_at_ms IS NULL
)
BEGIN
    SELECT RAISE(ABORT,'stale approval');
END;
CREATE TRIGGER journal_check_approval BEFORE UPDATE OF state ON tool_journal
WHEN OLD.state='pending_approval' AND NEW.state='dispatched' AND NOT EXISTS (
    SELECT 1 FROM approvals WHERE execution_id=NEW.execution_id AND state='consumed'
)
BEGIN
    SELECT RAISE(ABORT,'unconsumed approval');
END;

CREATE TABLE deliverables (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    deliverable_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    resource_ref TEXT NOT NULL,
    sha256 TEXT NOT NULL CHECK (length(sha256)=64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    state TEXT NOT NULL CHECK (state IN ('preparing','ready','invalidated')),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,deliverable_id,version),
    UNIQUE (owner_id,space_id,resource_ref),
    FOREIGN KEY (owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
CREATE INDEX deliverables_by_task ON deliverables(owner_id,space_id,task_id,state);
CREATE TRIGGER deliverable_frozen BEFORE UPDATE OF owner_id,space_id,deliverable_id,version,task_id,
    resource_ref,sha256 ON deliverables
BEGIN
    SELECT RAISE(ABORT,'immutable deliverable version');
END;

CREATE TABLE feedback_events (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    task_id TEXT,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json) AND json_type(payload_json)='object'),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,event_id),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY (owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
CREATE INDEX feedback_by_task ON feedback_events(owner_id,space_id,task_id,created_at_ms);

CREATE TABLE evidence_candidates (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    candidate_id TEXT NOT NULL,
    source_event_id TEXT NOT NULL,
    target_ref TEXT NOT NULL,
    signal TEXT NOT NULL,
    independence_key TEXT NOT NULL,
    evidence_json TEXT NOT NULL CHECK (json_valid(evidence_json)),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,candidate_id),
    UNIQUE (owner_id,space_id,target_ref,signal,independence_key),
    FOREIGN KEY (owner_id,space_id,source_event_id) REFERENCES feedback_events(owner_id,space_id,event_id)
) STRICT;

CREATE TABLE memories (
    row_id INTEGER NOT NULL PRIMARY KEY,
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    memory_id TEXT NOT NULL,
    scope_id TEXT NOT NULL,
    slot_key TEXT NOT NULL,
    value_json TEXT NOT NULL CHECK (json_valid(value_json)),
    value_hash TEXT NOT NULL CHECK (length(value_hash)=64 AND value_hash NOT GLOB '*[^0-9a-f]*'),
    origin TEXT NOT NULL CHECK (origin IN ('explicit_default','inferred_ref')),
    source_event_id TEXT NOT NULL,
    profile_revision INTEGER NOT NULL CHECK (profile_revision>0),
    is_head INTEGER NOT NULL CHECK (is_head IN (0,1)),
    state TEXT NOT NULL CHECK (state IN ('current','revoked','suppressed')),
    evidence_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(evidence_json) AND json_type(evidence_json)='array'),
    search_tokens TEXT NOT NULL DEFAULT '',
    quality_state TEXT NOT NULL DEFAULT 'active'
        CHECK (quality_state IN ('active','downranked','quarantined')),
    quality_revision INTEGER NOT NULL DEFAULT 0 CHECK (quality_revision >= 0),
    last_used_at_ms INTEGER,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    base_revision INTEGER CHECK (base_revision > 0),
    operation_id TEXT NOT NULL,
    origin_device_id TEXT NOT NULL,
    deleted_at_ms INTEGER,
    UNIQUE (owner_id, operation_id),
    UNIQUE (owner_id,space_id,memory_id,revision),
    UNIQUE (owner_id,space_id,memory_id,profile_revision),
    CHECK (origin<>'explicit_default' OR quality_state='active'),
    CHECK (base_revision IS NULL OR base_revision<revision),
    FOREIGN KEY (owner_id,space_id,source_event_id)
        REFERENCES feedback_events(owner_id,space_id,event_id),
    FOREIGN KEY (owner_id,space_id,memory_id,base_revision)
        REFERENCES memories(owner_id,space_id,memory_id,revision)
) STRICT;
CREATE UNIQUE INDEX memory_head ON memories(owner_id,space_id,memory_id) WHERE is_head=1;
CREATE INDEX memory_recall ON memories(owner_id,space_id,scope_id,slot_key,state,is_head,quality_state);
CREATE INDEX memory_snapshot ON memories(owner_id,space_id,profile_revision);
CREATE TRIGGER memory_version_frozen BEFORE UPDATE OF owner_id,space_id,memory_id,scope_id,slot_key,
    value_json,value_hash,origin,source_event_id,profile_revision,state,evidence_json,privacy_mode,
    scope_json,revision,base_revision,operation_id,origin_device_id,deleted_at_ms ON memories
BEGIN
    SELECT RAISE(ABORT,'immutable memory revision');
END;

CREATE TABLE session_summaries (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    summary_id TEXT NOT NULL,
    body_json TEXT NOT NULL CHECK (json_valid(body_json)),
    context_hash TEXT NOT NULL CHECK (length(context_hash)=64 AND context_hash NOT GLOB '*[^0-9a-f]*'),
    invalidated_at_ms INTEGER,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    base_revision INTEGER CHECK (base_revision > 0),
    operation_id TEXT NOT NULL,
    origin_device_id TEXT NOT NULL,
    deleted_at_ms INTEGER,
    UNIQUE (owner_id, operation_id),
    PRIMARY KEY (owner_id,space_id,summary_id),
    FOREIGN KEY (owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;

CREATE TABLE skills (
    row_id INTEGER NOT NULL PRIMARY KEY,
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    slug TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version>0),
    state TEXT NOT NULL DEFAULT 'draft' CHECK (state IN
        ('draft','frozen','approved','publishing','active','archived','invalidated')),
    package_hash TEXT CHECK (length(package_hash)=64 AND package_hash NOT GLOB '*[^0-9a-f]*'),
    previous_active_version INTEGER,
    approval_id TEXT,
    publish_id TEXT,
    archive_ref TEXT,
    search_tokens TEXT NOT NULL DEFAULT '',
    quality_state TEXT NOT NULL DEFAULT 'active'
        CHECK (quality_state IN ('active','downranked','quarantined')),
    quality_revision INTEGER NOT NULL DEFAULT 0 CHECK (quality_revision >= 0),
    last_used_at_ms INTEGER,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    UNIQUE (owner_id,space_id,slug,version),
    UNIQUE (owner_id,space_id,publish_id),
    UNIQUE (owner_id,space_id,approval_id),
    CHECK (state IN ('draft','invalidated') OR package_hash IS NOT NULL),
    CHECK (state IN ('draft','frozen','invalidated') OR approval_id IS NOT NULL),
    CHECK (state NOT IN ('publishing','active','archived') OR
        (publish_id IS NOT NULL AND archive_ref IS NOT NULL)),
    CHECK (previous_active_version IS NULL OR previous_active_version<>version),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY (owner_id,space_id,slug,previous_active_version)
        REFERENCES skills(owner_id,space_id,slug,version),
    FOREIGN KEY (owner_id,space_id,approval_id) REFERENCES approvals(owner_id,space_id,approval_id)
) STRICT;
CREATE UNIQUE INDEX skill_active ON skills(owner_id,space_id,slug) WHERE state='active';
CREATE INDEX skill_recovery ON skills(owner_id,space_id,state);
CREATE TRIGGER skill_initial BEFORE INSERT ON skills WHEN NEW.state<>'draft'
BEGIN
    SELECT RAISE(ABORT,'new skills start as drafts');
END;
CREATE TRIGGER skill_snapshot BEFORE UPDATE ON skills
WHEN (NEW.owner_id,NEW.space_id,NEW.slug,NEW.version) IS NOT (OLD.owner_id,OLD.space_id,OLD.slug,OLD.version)
  OR (OLD.state<>'draft' AND (NEW.package_hash IS NOT OLD.package_hash
      OR NEW.previous_active_version IS NOT OLD.previous_active_version))
  OR (OLD.approval_id IS NOT NULL AND NEW.approval_id IS NOT OLD.approval_id)
  OR (OLD.publish_id IS NOT NULL AND (NEW.publish_id IS NOT OLD.publish_id OR NEW.archive_ref IS NOT OLD.archive_ref))
BEGIN
    SELECT RAISE(ABORT,'frozen skill package or publication');
END;
CREATE TRIGGER skill_transition BEFORE UPDATE OF state ON skills
WHEN OLD.state<>NEW.state AND NOT (
    (OLD.state='draft' AND NEW.state='frozen')
    OR (OLD.state='frozen' AND NEW.state='approved')
    OR (OLD.state='approved' AND NEW.state='publishing')
    OR (OLD.state='publishing' AND NEW.state='active')
    OR (OLD.state='active' AND NEW.state='archived')
    OR (OLD.state<>'archived' AND NEW.state='invalidated')
)
BEGIN
    SELECT RAISE(ABORT,'invalid skill transition');
END;
CREATE TRIGGER skill_permission BEFORE UPDATE OF state ON skills
WHEN NEW.state IN ('approved','publishing','active') AND NOT EXISTS (
    SELECT 1 FROM approvals AS a JOIN tool_journal AS j USING(owner_id,space_id,execution_id)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.approval_id=NEW.approval_id
      AND a.state=CASE WHEN NEW.state='approved' THEN 'approved' ELSE 'consumed' END
      AND j.tool_name='skill.publish'
      AND json_extract(j.request_json,'$.slug')=NEW.slug
      AND json_extract(j.request_json,'$.version')=NEW.version
      AND json_extract(j.request_json,'$.package_hash')=NEW.package_hash
      AND json_extract(j.request_json,'$.previous_active_version') IS NEW.previous_active_version
)
BEGIN
    SELECT RAISE(ABORT,'skill approval mismatch');
END;

CREATE TABLE audit_logs (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    audit_id TEXT NOT NULL,
    task_id TEXT,
    execution_id TEXT,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json) AND json_type(payload_json)='object'),
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,audit_id),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY (owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY (owner_id,space_id,execution_id) REFERENCES tool_journal(owner_id,space_id,execution_id)
) STRICT;
CREATE INDEX audit_by_task ON audit_logs(owner_id,space_id,task_id,created_at_ms);

CREATE TRIGGER feedback_events_no_update BEFORE UPDATE ON feedback_events
BEGIN
    SELECT RAISE(ABORT,'append only feedback_events');
END;
CREATE TRIGGER feedback_events_no_delete BEFORE DELETE ON feedback_events
BEGIN
    SELECT RAISE(ABORT,'append only feedback_events');
END;
CREATE TRIGGER evidence_candidates_no_update BEFORE UPDATE ON evidence_candidates
BEGIN
    SELECT RAISE(ABORT,'append only evidence_candidates');
END;
CREATE TRIGGER evidence_candidates_no_delete BEFORE DELETE ON evidence_candidates
BEGIN
    SELECT RAISE(ABORT,'append only evidence_candidates');
END;
CREATE TRIGGER audit_logs_no_update BEFORE UPDATE ON audit_logs
BEGIN
    SELECT RAISE(ABORT,'append only audit_logs');
END;
CREATE TRIGGER audit_logs_no_delete BEFORE DELETE ON audit_logs
BEGIN
    SELECT RAISE(ABORT,'append only audit_logs');
END;

CREATE TABLE event_outbox (
    owner_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    destination TEXT NOT NULL CHECK (destination IN ('sse','local','platform_audit')),
    audience TEXT NOT NULL,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json) AND json_type(payload_json)='object'),
    seq INTEGER,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','acked','blocked','cancelled')),
    attempt_count INTEGER NOT NULL DEFAULT 0 CHECK (attempt_count>=0),
    next_attempt_at_ms INTEGER,
    acknowledged_at_ms INTEGER,
    privacy_mode TEXT NOT NULL CHECK (privacy_mode IN ('sync_to_platform','local_only')),
    scope_json TEXT NOT NULL CHECK (json_valid(scope_json) AND json_type(scope_json)='object'
        AND (json_type(scope_json,'$.privacy_mode') IS NULL OR json_extract(scope_json,'$.privacy_mode') IS privacy_mode)),
    created_at_ms INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (owner_id,space_id,event_id,destination,audience),
    UNIQUE (owner_id,space_id,seq),
    CHECK ((destination='sse' AND seq IS NOT NULL AND seq>0)
        OR (destination<>'sse' AND seq IS NULL)),
    CHECK ((state='acked')=(acknowledged_at_ms IS NOT NULL)),
    CHECK (destination<>'platform_audit' OR privacy_mode='sync_to_platform'),
    FOREIGN KEY (owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;
CREATE INDEX outbox_due ON event_outbox(owner_id,destination,state,next_attempt_at_ms);
CREATE TRIGGER outbox_frozen BEFORE UPDATE OF owner_id,space_id,event_id,destination,audience,
    event_type,payload_json,seq,privacy_mode,scope_json ON event_outbox
BEGIN
    SELECT RAISE(ABORT,'immutable event envelope');
END;
CREATE TRIGGER platform_audit_guard BEFORE INSERT ON event_outbox
WHEN NEW.destination='platform_audit' AND NOT EXISTS (
    SELECT 1 FROM spaces WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
      AND privacy_mode='sync_to_platform' AND deleted_at_ms IS NULL
)
BEGIN
    SELECT RAISE(ABORT,'platform audit blocked');
END;
CREATE TRIGGER space_restrict AFTER UPDATE OF privacy_mode,deleted_at_ms ON spaces
WHEN NEW.privacy_mode='local_only' OR NEW.deleted_at_ms IS NOT NULL
BEGIN
    UPDATE event_outbox SET state='cancelled',next_attempt_at_ms=NULL
    WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND destination='platform_audit'
      AND state IN ('pending','blocked');
END;

-- SSE 每个工作线的 head_seq 在成功插入后自动推进。裁窗同步推进 floor 并删除前缀。
CREATE TRIGGER sse_next BEFORE INSERT ON event_outbox
WHEN NEW.destination='sse' AND NEW.seq IS NOT (
    SELECT head_seq+1 FROM spaces WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
)
BEGIN
    SELECT RAISE(ABORT,'invalid stream sequence');
END;
CREATE TRIGGER sse_advance AFTER INSERT ON event_outbox WHEN NEW.destination='sse'
BEGIN
    UPDATE spaces SET head_seq=NEW.seq WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id;
END;
CREATE TRIGGER sse_trim AFTER UPDATE OF trimmed_through ON spaces WHEN NEW.trimmed_through>OLD.trimmed_through
BEGIN
    DELETE FROM event_outbox WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
        AND destination='sse' AND seq<=NEW.trimmed_through;
END;
CREATE TRIGGER sse_keep_window BEFORE DELETE ON event_outbox
WHEN OLD.destination='sse' AND OLD.seq>(
    SELECT trimmed_through FROM spaces WHERE owner_id=OLD.owner_id AND space_id=OLD.space_id
)
BEGIN
    SELECT RAISE(ABORT,'advance stream floor before deleting replay rows');
END;
CREATE TRIGGER space_watermarks BEFORE UPDATE ON spaces
WHEN NEW.trimmed_through<OLD.trimmed_through OR NEW.head_seq<OLD.head_seq
    OR NEW.policy_revision<OLD.policy_revision OR NEW.profile_revision<OLD.profile_revision
    OR (NEW.head_seq<>OLD.head_seq AND NOT EXISTS (
        SELECT 1 FROM event_outbox WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
        AND destination='sse' AND seq=NEW.head_seq))
BEGIN
    SELECT RAISE(ABORT,'invalid watermark transition');
END;

-- search_tokens 由 Rust 统一产生 CJK 2+1-gram。两个索引仅含当前可召回的本地投影。
CREATE VIRTUAL TABLE memories_fts USING fts5(search_tokens, tokenize='unicode61');
CREATE TRIGGER memories_index_insert AFTER INSERT ON memories
WHEN NEW.is_head=1 AND NEW.state='current' AND NEW.deleted_at_ms IS NULL AND NEW.quality_state<>'quarantined'
BEGIN
    INSERT INTO memories_fts(rowid,search_tokens) VALUES(NEW.row_id,NEW.search_tokens);
END;
CREATE TRIGGER memories_index_update AFTER UPDATE OF is_head,state,search_tokens,quality_state ON memories
BEGIN
    DELETE FROM memories_fts WHERE rowid=OLD.row_id;
    INSERT INTO memories_fts(rowid,search_tokens) SELECT NEW.row_id,NEW.search_tokens
        WHERE NEW.is_head=1 AND NEW.state='current' AND NEW.deleted_at_ms IS NULL AND NEW.quality_state<>'quarantined';
END;
CREATE TRIGGER memories_index_delete AFTER DELETE ON memories
BEGIN
    DELETE FROM memories_fts WHERE rowid=OLD.row_id;
END;

CREATE VIRTUAL TABLE skill_fts USING fts5(search_tokens, tokenize='unicode61');
CREATE TRIGGER skills_index_insert AFTER INSERT ON skills
WHEN NEW.state='active' AND NEW.quality_state<>'quarantined'
BEGIN
    INSERT INTO skill_fts(rowid,search_tokens) VALUES(NEW.row_id,NEW.search_tokens);
END;
CREATE TRIGGER skills_index_update AFTER UPDATE OF state,search_tokens,quality_state ON skills
BEGIN
    DELETE FROM skill_fts WHERE rowid=OLD.row_id;
    INSERT INTO skill_fts(rowid,search_tokens) SELECT NEW.row_id,NEW.search_tokens
        WHERE NEW.state='active' AND NEW.quality_state<>'quarantined';
END;
CREATE TRIGGER skills_index_delete AFTER DELETE ON skills
BEGIN
    DELETE FROM skill_fts WHERE rowid=OLD.row_id;
END;

PRAGMA user_version = 1;
COMMIT;
