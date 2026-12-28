-- One root, one main assignment. Reserve the root *before* its original
-- writer inserts tasks. The back edge prevents committing just a reservation.
-- No new fields in old budgets, routes, grants, or model receipts.
CREATE TABLE assignment_origin(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    session_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,task_id),
    UNIQUE(owner_id,space_id,task_id,session_id,assignment_id),
    FOREIGN KEY(owner_id,space_id,task_id,session_id,assignment_id)
        REFERENCES assignment(owner_id,space_id,task_id,session_id,assignment_id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE TRIGGER assignment_new_root BEFORE INSERT ON assignment_origin
WHEN NEW.owner_id IS NOT (SELECT owner_id FROM personal_home)
 OR EXISTS(SELECT 1 FROM tasks WHERE owner_id=NEW.owner_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'assignment requires a new local owner root'); END;
CREATE TRIGGER assignment_origin_fixed BEFORE UPDATE ON assignment_origin
BEGIN SELECT RAISE(ABORT,'fixed root reservation'); END;
CREATE TRIGGER assignment_origin_keep BEFORE DELETE ON assignment_origin
BEGIN SELECT RAISE(ABORT,'keep root reservation'); END;
-- B2 meters only the single root run. Match the original root even when
-- a child is submitted from another project.
CREATE TRIGGER assignment_no_child BEFORE INSERT ON tasks
WHEN NEW.parent_task_id IS NOT NULL AND EXISTS(
    SELECT 1 FROM assignment_origin WHERE owner_id=NEW.owner_id
      AND space_id=NEW.root_space_id AND task_id=NEW.root_task_id)
BEGIN SELECT RAISE(ABORT,'assignment cannot have children'); END;
CREATE TRIGGER assignment_local_marker BEFORE INSERT ON task_operations
WHEN NEW.kind='b2.assignment.v1' AND NOT EXISTS(
    SELECT 1 FROM assignment_origin WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'unbound local assignment'); END;

CREATE UNIQUE INDEX bot_gate_key ON dispatch_gates(owner_id,space_id,task_id,run_id,kind);
CREATE TABLE assignment(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    session_id TEXT NOT NULL, run_id TEXT NOT NULL CHECK(length(run_id)=64 AND run_id NOT GLOB '*[^0-9a-f]*'),
    assignment_id TEXT NOT NULL CHECK(length(assignment_id)=32 AND assignment_id NOT GLOB '*[^0-9a-f]*'),
    kind TEXT NOT NULL CHECK(kind IN ('local','bot_model')),
    bot_id TEXT NOT NULL, version INTEGER NOT NULL, binding_rev INTEGER NOT NULL,
    grant_epoch INTEGER NOT NULL, profile_epoch INTEGER NOT NULL, binding_epoch INTEGER NOT NULL,
    project_epoch INTEGER NOT NULL, intent_id TEXT NOT NULL, op_ref TEXT NOT NULL,
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
    input_digest TEXT NOT NULL CHECK(length(input_digest)=64),
    acceptance_digest TEXT NOT NULL CHECK(length(acceptance_digest)=64),
    evidence_digest TEXT NOT NULL CHECK(length(evidence_digest)=64),
    max_attempts INTEGER NOT NULL CHECK(max_attempts>0),
    route TEXT NOT NULL CHECK(json_valid(route) AND json_type(route)='object'),
    dependencies TEXT NOT NULL CHECK(json_valid(dependencies) AND json_type(dependencies)='array'),
    dependency_digest TEXT NOT NULL CHECK(length(dependency_digest)=64),
    model_run TEXT GENERATED ALWAYS AS (CASE WHEN kind='bot_model' THEN run_id END) STORED,
    model_claim INTEGER GENERATED ALWAYS AS (CASE WHEN kind='bot_model' THEN 1 END) STORED,
    PRIMARY KEY(owner_id,space_id,task_id,run_id,assignment_id),
    UNIQUE(owner_id,space_id,task_id), UNIQUE(owner_id,space_id,assignment_id),
    UNIQUE(owner_id,space_id,task_id,session_id,assignment_id),
    UNIQUE(owner_id,space_id,intent_id), UNIQUE(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id,task_id,session_id,assignment_id)
        REFERENCES assignment_origin(owner_id,space_id,task_id,session_id,assignment_id),
    FOREIGN KEY(owner_id,space_id,task_id,session_id) REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,op_ref) REFERENCES bot_operation(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id,bot_id,binding_rev,version)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev,version),
    FOREIGN KEY(owner_id,space_id,assignment_id,model_claim)
        REFERENCES assignment_claim(owner_id,space_id,assignment_id,generation) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,task_id,model_run,kind)
        REFERENCES dispatch_gates(owner_id,space_id,task_id,run_id,kind) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX assignment_member ON assignment(owner_id,bot_id,space_id,task_id);
CREATE TRIGGER assignment_fixed BEFORE UPDATE ON assignment
BEGIN SELECT RAISE(ABORT,'fixed assignment'); END;
CREATE TRIGGER assignment_keep BEFORE DELETE ON assignment
BEGIN SELECT RAISE(ABORT,'keep assignment'); END;

-- The operation digest covers all frozen choices (including the ordered
-- dependency digest) and is recomputed by the authenticated writer.
CREATE TRIGGER assignment_admit BEFORE INSERT ON assignment
WHEN NEW.dependency_digest IS NOT ctsk9_sha256(NEW.dependencies)
 OR NOT EXISTS(
    SELECT 1 FROM bot_operation o JOIN bot_binding b USING(owner_id,space_id,bot_id)
    JOIN bot_profile f USING(owner_id,bot_id)
    JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
    JOIN bot_trial tr USING(owner_id,space_id,bot_id,trial_id)
    JOIN bot_trial_project cp ON cp.owner_id=tr.owner_id AND cp.space_id=tr.space_id
      AND cp.project_epoch=tr.project_epoch AND cp.policy_revision=tr.policy_revision
      AND (tr.channel='local' OR cp.model_enabled=1)
    JOIN submission_gates sg USING(owner_id,space_id)
    JOIN tasks t USING(owner_id,space_id)
    JOIN visible_sessions h USING(owner_id,space_id,session_id)
    WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id AND o.op_ref=NEW.op_ref
      AND o.action='assignment.request' AND o.target_id=NEW.intent_id AND o.request_digest=NEW.request_digest
      AND b.bot_id=NEW.bot_id AND b.binding_rev=NEW.binding_rev AND b.status='verified'
      AND tr.channel=CASE NEW.kind WHEN 'local' THEN 'local' ELSE 'model' END
      -- Only the assignment carries a session permit. Check its live value
      -- and the session/policy/epoch digest below, independently of the trial.
      AND json_extract(tr.config_json,'$.route')=CASE NEW.kind
          WHEN 'local' THEN NEW.route
          WHEN 'bot_model' THEN json_remove(NEW.route,'$.permit') END
      AND json_extract(tr.config_json,'$.dependencies')=NEW.dependencies
      AND json_type(tr.config_json,'$.budget.max_calls')='integer'
      AND json_extract(tr.config_json,'$.budget.max_calls')>=NEW.max_attempts
      AND b.grant_epoch=NEW.grant_epoch AND b.control_epoch=NEW.binding_epoch
      AND f.status='active' AND f.control_epoch=NEW.profile_epoch
      AND sg.enabled=1 AND sg.generation=NEW.project_epoch AND h.archived=0
      AND t.task_id=NEW.task_id AND t.session_id=NEW.session_id AND t.parent_task_id IS NULL
      AND t.root_task_id=t.task_id AND t.root_space_id=t.space_id AND t.outcome='pending'
      AND t.acceptance_revision=1 AND ctsk9_sha256(t.goal)=NEW.input_digest
      AND ctsk9_sha256(t.acceptance_json)=NEW.acceptance_digest)
 OR (NEW.kind='local' AND NOT EXISTS(
    SELECT 1 FROM project_status t JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
    JOIN dispatch_gates g USING(owner_id,space_id,task_id)
    JOIN task_operations o USING(owner_id,space_id,task_id)
    JOIN execution_routes e USING(execution_id)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.task_id=NEW.task_id
      AND t.state='queued' AND r.execution_id=NEW.run_id AND r.attempt=1
      AND g.kind='local' AND g.run_id=r.execution_id AND g.held=0
      AND o.kind='b2.assignment.v1' AND o.operation_key=t.task_id AND o.fingerprint=NEW.request_digest
      AND json_extract(e.route,'$.turn.skill') IS NULL AND json_extract(NEW.route,'$.meter')='local'))
 OR (NEW.kind='bot_model' AND NOT EXISTS(
    SELECT 1 FROM tasks t JOIN personal_text p USING(owner_id,space_id,task_id,session_id)
    JOIN personal_inference i USING(owner_id,space_id,task_id)
    JOIN model_access m USING(owner_id,space_id,session_id)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.task_id=NEW.task_id
      AND t.state='blocked' AND t.privacy_mode='sync_to_platform' AND i.status='running' AND p.grant_revision=1
      -- Both channels require the current network grant. Only API-key
      -- reservations store it in the original ledger's budget.
      AND m.permit=ctsk9_sha256(json_array(t.owner_id,t.space_id,t.session_id,
          (SELECT policy_revision FROM bot_trial_project WHERE owner_id=t.owner_id AND space_id=t.space_id),
          NEW.project_epoch))
      AND json_type(NEW.route,'$.permit')='text'
      AND m.permit=json_extract(NEW.route,'$.permit') AND i.model=json_extract(NEW.route,'$.model')
      AND json_type(NEW.route,'$.account')='text' AND length(json_extract(NEW.route,'$.account'))=64
      AND i.config_revision=json_extract(NEW.route,'$.config_revision')
      AND json_type(t.budget_json,'$.max_model_attempts')='integer'
      AND ((json_extract(NEW.route,'$.meter')='single'
            AND json_extract(t.budget_json,'$.max_model_attempts')=1
            AND json_type(t.budget_json,'$.project_permit') IS NULL
            AND json_extract(NEW.route,'$.billing')='chatgpt_plan'
            AND json_extract(NEW.route,'$.auth_method')='chatgpt_oauth'
            AND json_extract(NEW.route,'$.provider')='openai'
            AND json_extract(t.budget_json,'$.account_label') GLOB 'ChatGPT [0-9][0-9][0-9][0-9]')
        OR (json_extract(NEW.route,'$.meter')='rounds'
            AND json_extract(t.budget_json,'$.max_model_attempts')=6
            AND json_extract(t.budget_json,'$.project_permit')=m.permit
            AND json_extract(NEW.route,'$.billing')='api_project'
            AND json_extract(NEW.route,'$.auth_method')='api_key'
            AND json_extract(NEW.route,'$.provider')=CASE json_extract(t.budget_json,'$.account_label')
                WHEN 'OpenAI' THEN 'openai' WHEN 'Claude' THEN 'anthropic'
                WHEN 'Gemini' THEN 'google' WHEN 'DeepSeek' THEN 'deepseek' END))
      AND json_type(t.budget_json,'$.history_v1') IS NULL AND json_type(t.budget_json,'$.team') IS NULL
      AND json_type(t.budget_json,'$.decision_for') IS NULL
      AND json_extract(i.scope_json,'$.privacy_mode')='local_only'
      AND NOT EXISTS(SELECT 1 FROM history_attempts x WHERE x.owner_id=t.owner_id AND x.task_id=t.task_id)))
BEGIN SELECT RAISE(ABORT,'invalid assignment admission'); END;

-- Immutable reverse index over the original order. Skill entries are the
-- ordered skills[] subset. No Electron directory lookup or turn.skill rewrite.
CREATE TABLE assignment_dependency(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>0), spec TEXT NOT NULL CHECK(json_valid(spec)),
    kind TEXT GENERATED ALWAYS AS (json_extract(spec,'$.kind')) STORED NOT NULL
        CHECK(kind IN ('skill','tool','source','model')),
    object_id TEXT GENERATED ALWAYS AS (json_extract(spec,'$.id')) STORED NOT NULL CHECK(length(object_id)>0),
    version INTEGER GENERATED ALWAYS AS (json_extract(spec,'$.version')) STORED NOT NULL CHECK(version>0),
    digest TEXT GENERATED ALWAYS AS (json_extract(spec,'$.digest')) STORED NOT NULL CHECK(length(digest)=64),
    CHECK(json_type(spec,'$.purpose') IS 'text' AND length(json_extract(spec,'$.purpose'))>0
        AND json_type(spec,'$.required') IN ('true','false') AND json_type(spec,'$.required') IS NOT NULL),
    PRIMARY KEY(owner_id,space_id,assignment_id,ordinal),
    UNIQUE(owner_id,space_id,assignment_id,kind,object_id,version),
    FOREIGN KEY(owner_id,space_id,assignment_id) REFERENCES assignment(owner_id,space_id,assignment_id)
) STRICT;
CREATE INDEX assignment_resource ON assignment_dependency(owner_id,space_id,kind,object_id,version);
CREATE VIEW bot_active_skill AS
SELECT s.owner_id,s.space_id,s.slug,s.version,s.package_hash FROM skills s
JOIN approvals a USING(owner_id,space_id,approval_id)
JOIN tool_journal j USING(owner_id,space_id,execution_id)
WHERE s.state='active' AND s.quality_state<>'quarantined' AND s.privacy_mode='local_only'
  AND j.privacy_mode='local_only' AND j.scope_json=s.scope_json AND j.execution_id=s.publish_id
  AND j.tool_name='skill.publish' AND j.tool_version='1' AND j.state='completed'
  AND j.result_hash=s.package_hash AND a.state='consumed' AND a.actor_id=s.owner_id;
CREATE TRIGGER assignment_dependencies AFTER INSERT ON assignment
BEGIN
    INSERT INTO assignment_dependency(owner_id,space_id,assignment_id,ordinal,spec)
    SELECT NEW.owner_id,NEW.space_id,NEW.assignment_id,key+1,value FROM json_each(NEW.dependencies);
END;
CREATE TRIGGER assignment_dependency_admit BEFORE INSERT ON assignment_dependency
WHEN NOT EXISTS(SELECT 1 FROM assignment a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
    AND a.assignment_id=NEW.assignment_id
    AND json_extract(a.dependencies,'$['||(NEW.ordinal-1)||']')=NEW.spec)
 OR (NEW.kind='skill' AND NOT EXISTS(SELECT 1 FROM bot_active_skill s
    WHERE s.owner_id=NEW.owner_id AND s.space_id=NEW.space_id AND s.slug=NEW.object_id
      AND s.version=NEW.version AND s.package_hash=NEW.digest))
BEGIN SELECT RAISE(ABORT,'invalid assignment dependency'); END;
CREATE TRIGGER assignment_dependency_fixed BEFORE UPDATE ON assignment_dependency
BEGIN SELECT RAISE(ABORT,'fixed assignment dependency'); END;
CREATE TRIGGER assignment_dependency_keep BEFORE DELETE ON assignment_dependency
BEGIN SELECT RAISE(ABORT,'keep assignment dependency'); END;

CREATE TRIGGER bot_model_gate BEFORE INSERT ON dispatch_gates
WHEN NEW.kind='bot_model' AND NOT EXISTS(
    SELECT 1 FROM assignment a JOIN task_writers w USING(owner_id,space_id,task_id)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.task_id
      AND a.kind=NEW.kind AND a.run_id=NEW.run_id AND w.writer='core' AND w.generation=NEW.writer_generation
      AND NEW.gate_revision=1 AND NEW.held=0)
BEGIN SELECT RAISE(ABORT,'invalid bot model gate'); END;

-- Visibility follows the original content grant, independent of the
-- current network permit. The caller must still verify read authority.
CREATE VIEW bot_model_status AS
SELECT a.owner_id,a.space_id,a.task_id,a.session_id,a.run_id,a.assignment_id,
       t.state,t.outcome,t.revision,i.status,g.gate_revision,g.held
FROM assignment a JOIN tasks t USING(owner_id,space_id,task_id,session_id)
JOIN visible_sessions h USING(owner_id,space_id,session_id)
JOIN personal_text p USING(owner_id,space_id,task_id,session_id)
JOIN messages m USING(owner_id,space_id,session_id,message_id)
JOIN personal_inference i USING(owner_id,space_id,task_id)
JOIN dispatch_gates g USING(owner_id,space_id,task_id,run_id,kind)
JOIN task_writers w USING(owner_id,space_id,task_id)
WHERE a.kind='bot_model' AND a.owner_id=(SELECT owner_id FROM personal_home)
  AND t.parent_task_id IS NULL AND t.root_task_id=t.task_id AND t.root_space_id=t.space_id
  AND t.privacy_mode='sync_to_platform' AND m.privacy_mode=t.privacy_mode AND m.scope_json=t.scope_json
  AND m.deleted_at_ms IS NULL AND p.grant_revision=1 AND h.archived=0
  AND w.writer='core' AND w.generation=g.writer_generation;

-- Input to dispatch_open, never the other way round. The original C2 view
-- checks task state, held bit, run identity, writer and submission gates.
CREATE VIEW bot_dispatch_eligible AS
SELECT a.owner_id,a.space_id,a.task_id,a.run_id,a.kind
FROM assignment a JOIN bot_profile f USING(owner_id,bot_id)
JOIN bot_binding b USING(owner_id,space_id,bot_id,binding_rev,grant_epoch)
JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev,version)
JOIN bot_trial tr USING(owner_id,space_id,bot_id,trial_id)
JOIN bot_trial_project cp ON cp.owner_id=tr.owner_id AND cp.space_id=tr.space_id
    AND cp.project_epoch=tr.project_epoch AND cp.policy_revision=tr.policy_revision
    AND (tr.channel='local' OR cp.model_enabled=1)
JOIN submission_gates s USING(owner_id,space_id)
JOIN visible_sessions h USING(owner_id,space_id,session_id)
WHERE b.status='verified' AND f.status='active' AND s.generation=a.project_epoch AND h.archived=0
 AND (a.kind='local' OR EXISTS(
     SELECT 1 FROM bot_model_status m JOIN model_access access USING(owner_id,space_id,session_id)
     WHERE m.owner_id=a.owner_id AND m.space_id=a.space_id AND m.task_id=a.task_id
       AND m.status='running' AND access.permit=json_extract(a.route,'$.permit')))
 AND NOT EXISTS(SELECT 1 FROM assignment_dependency d
    WHERE d.owner_id=a.owner_id AND d.space_id=a.space_id AND d.assignment_id=a.assignment_id
      AND d.kind='skill' AND json_extract(d.spec,'$.required')=1
      AND NOT EXISTS(SELECT 1 FROM bot_active_skill k WHERE k.owner_id=d.owner_id AND k.space_id=d.space_id
          AND k.slug=d.object_id AND k.version=d.version AND k.package_hash=d.digest));

-- Monotonic, append-only claims. Runtime authenticates the holder and the
-- approval at the write boundary. An old epoch or expired lease is not live.
CREATE TABLE assignment_claim(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK(generation>0),
    holder TEXT NOT NULL CHECK(length(holder)=64),
    decision_digest TEXT NOT NULL UNIQUE CHECK(length(decision_digest)=64),
    until_ms INTEGER NOT NULL,
    profile_epoch INTEGER NOT NULL, binding_epoch INTEGER NOT NULL, gate_revision INTEGER NOT NULL,
    PRIMARY KEY(owner_id,space_id,assignment_id,generation),
    FOREIGN KEY(owner_id,space_id,assignment_id) REFERENCES assignment(owner_id,space_id,assignment_id)
) STRICT;
CREATE TRIGGER assignment_claim_fixed BEFORE UPDATE ON assignment_claim
BEGIN SELECT RAISE(ABORT,'fixed assignment claim'); END;
CREATE TRIGGER assignment_claim_keep BEFORE DELETE ON assignment_claim
BEGIN SELECT RAISE(ABORT,'keep assignment claim'); END;

-- Initial model claim precedes the blocked -> running transition. It does
-- not make a blocked root dispatchable. Fresh claims need a new approval.
CREATE VIEW bot_claimable AS
SELECT a.owner_id,a.space_id,a.assignment_id,a.task_id,a.run_id,f.control_epoch AS profile_epoch,
       b.control_epoch AS binding_epoch,g.gate_revision,a.max_attempts,
       coalesce((SELECT max(generation) FROM assignment_claim c WHERE c.owner_id=a.owner_id
           AND c.space_id=a.space_id AND c.assignment_id=a.assignment_id),0) AS generation
FROM assignment a JOIN bot_dispatch_eligible e USING(owner_id,space_id,task_id,run_id,kind)
JOIN bot_profile f USING(owner_id,bot_id)
JOIN bot_binding b USING(owner_id,space_id,bot_id)
JOIN submission_gates sg USING(owner_id,space_id)
JOIN tasks t USING(owner_id,space_id,task_id,session_id)
JOIN task_writers w USING(owner_id,space_id,task_id)
JOIN dispatch_gates g USING(owner_id,space_id,task_id,run_id,kind)
WHERE t.outcome='pending' AND sg.enabled=1 AND g.held=0 AND w.writer='core'
  AND w.generation=g.writer_generation AND json_extract(t.grant_json,'$.hold') IS NULL
  AND (t.state IN ('queued','running') OR (a.kind='bot_model' AND t.state='blocked' AND t.revision=1));
CREATE TRIGGER assignment_claim_admit BEFORE INSERT ON assignment_claim
WHEN NEW.until_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER)
 OR NOT EXISTS(SELECT 1 FROM bot_claimable v WHERE v.owner_id=NEW.owner_id AND v.space_id=NEW.space_id
    AND v.assignment_id=NEW.assignment_id AND v.generation+1=NEW.generation
    AND v.profile_epoch=NEW.profile_epoch AND v.binding_epoch=NEW.binding_epoch AND v.gate_revision=NEW.gate_revision)
BEGIN SELECT RAISE(ABORT,'stale assignment claim'); END;
CREATE VIEW bot_live_claim AS
SELECT v.* FROM bot_claimable v JOIN assignment_claim c
 USING(owner_id,space_id,assignment_id,generation,profile_epoch,binding_epoch,gate_revision)
WHERE c.until_ms>CAST(unixepoch('subsec')*1000 AS INTEGER);

-- No second cost or outcome column. Resolve each attempt from the original
-- immutable key. Only metered rounds count on multi-request API roots.
CREATE TABLE assignment_attempt(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    generation INTEGER NOT NULL, call_kind TEXT NOT NULL CHECK(call_kind IN ('single','round','tool')),
    execution_key TEXT NOT NULL, round INTEGER NOT NULL CHECK((call_kind='round' AND round BETWEEN 1 AND 6)
        OR (call_kind<>'round' AND round=0)), request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
    attempt_id TEXT GENERATED ALWAYS AS (json_array(call_kind,execution_key,round)) STORED,
    PRIMARY KEY(owner_id,call_kind,execution_key,round),
    UNIQUE(owner_id,space_id,assignment_id,attempt_id),
    FOREIGN KEY(owner_id,space_id,assignment_id,generation)
        REFERENCES assignment_claim(owner_id,space_id,assignment_id,generation)
) STRICT;
CREATE TRIGGER assignment_attempt_fixed BEFORE UPDATE ON assignment_attempt
BEGIN SELECT RAISE(ABORT,'fixed attempt'); END;
CREATE TRIGGER assignment_attempt_keep BEFORE DELETE ON assignment_attempt
BEGIN SELECT RAISE(ABORT,'keep attempt'); END;
CREATE TRIGGER assignment_attempt_admit BEFORE INSERT ON assignment_attempt
WHEN NOT EXISTS(
    SELECT 1 FROM bot_live_claim c JOIN assignment a USING(owner_id,space_id,assignment_id)
    JOIN dispatch_open g USING(owner_id,space_id,task_id,run_id)
    WHERE c.owner_id=NEW.owner_id AND c.space_id=NEW.space_id AND c.assignment_id=NEW.assignment_id
      AND c.generation=NEW.generation AND a.max_attempts>(SELECT count(*) FROM assignment_attempt x
          WHERE x.owner_id=c.owner_id AND x.space_id=c.space_id AND x.assignment_id=c.assignment_id)
      AND CASE NEW.call_kind
        WHEN 'single' THEN c.task_id=NEW.execution_key AND json_extract(a.route,'$.meter')='single'
          AND EXISTS(SELECT 1 FROM personal_inference i WHERE i.owner_id=c.owner_id AND i.space_id=c.space_id
             AND i.task_id=c.task_id AND i.status='running' AND i.request_digest=NEW.request_hash)
        WHEN 'round' THEN c.task_id=NEW.execution_key AND json_extract(a.route,'$.meter')='rounds'
          AND EXISTS(SELECT 1 FROM api_rounds r WHERE r.owner_id=c.owner_id AND r.space_id=c.space_id
             AND r.task_id=c.task_id AND r.round=NEW.round AND r.state='claimed' AND r.request_hash=NEW.request_hash)
        WHEN 'tool' THEN EXISTS(SELECT 1 FROM tool_journal j WHERE j.owner_id=c.owner_id AND j.space_id=c.space_id
             AND j.task_id=c.task_id AND j.execution_id=NEW.execution_key AND j.state='dispatched'
             AND j.request_hash=NEW.request_hash)
      END)
BEGIN SELECT RAISE(ABORT,'attempt has no live claim or execution'); END;

-- The ledger fills attempts only when entering running. Neither that write
-- nor settlement may silently switch the frozen channel or credential kind.
CREATE TRIGGER bot_model_meter BEFORE UPDATE OF budget_json,state ON tasks
WHEN EXISTS(SELECT 1 FROM assignment a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
    AND a.task_id=NEW.task_id AND a.kind='bot_model'
    AND (json_extract(NEW.budget_json,'$.attempts.'||NEW.task_id||'.channel') IS NOT json_extract(a.route,'$.billing')
      OR json_extract(NEW.budget_json,'$.attempts.'||NEW.task_id||'.provider') IS NOT json_extract(a.route,'$.provider')
      OR json_extract(NEW.budget_json,'$.attempts.'||NEW.task_id||'.auth_method') IS NOT json_extract(a.route,'$.auth_method')
      OR json_extract(NEW.budget_json,'$.attempts.'||NEW.task_id||'.config_revision') IS NOT json_extract(a.route,'$.config_revision')))
BEGIN SELECT RAISE(ABORT,'changed model billing route'); END;

-- Install the reverse association at the point the existing writer reserves
-- a real call. Invalid claims abort its transaction, including the reservation.
CREATE TRIGGER bot_model_start AFTER UPDATE OF state ON tasks
WHEN OLD.state='blocked' AND NEW.state='running' AND EXISTS(
    SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id AND kind='bot_model')
BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM bot_live_claim c JOIN dispatch_open g USING(owner_id,space_id,task_id,run_id)
        WHERE c.owner_id=NEW.owner_id AND c.space_id=NEW.space_id AND c.task_id=NEW.task_id)
        THEN RAISE(ABORT,'model dispatch requires current claim') END;
    INSERT INTO assignment_attempt
      SELECT c.owner_id,c.space_id,c.assignment_id,c.generation,'single',c.task_id,0,i.request_digest
      FROM bot_live_claim c JOIN personal_inference i USING(owner_id,space_id,task_id)
      WHERE c.owner_id=NEW.owner_id AND c.space_id=NEW.space_id AND c.task_id=NEW.task_id
        AND json_extract(NEW.budget_json,'$.max_model_attempts')=1;
END;
CREATE TRIGGER bot_round_start AFTER INSERT ON api_rounds
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN
    INSERT INTO assignment_attempt
      SELECT owner_id,space_id,assignment_id,generation,'round',task_id,NEW.round,NEW.request_hash
      FROM bot_live_claim WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id;
    SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'round requires current claim') END;
END;
CREATE TRIGGER bot_tool_start AFTER UPDATE OF state ON tool_journal
WHEN NEW.state='dispatched' AND OLD.state<>'dispatched' AND EXISTS(
    SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN
    INSERT INTO assignment_attempt
      SELECT owner_id,space_id,assignment_id,generation,'tool',NEW.execution_id,0,NEW.request_hash
      FROM bot_live_claim WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id;
    SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'tool requires current claim') END;
END;
CREATE TRIGGER bot_unit_start BEFORE UPDATE OF state ON task_units
WHEN NEW.state='running' AND EXISTS(SELECT 1 FROM assignment WHERE run_id=NEW.execution_id AND kind='local')
 AND NOT EXISTS(SELECT 1 FROM bot_live_claim WHERE run_id=NEW.execution_id)
BEGIN SELECT RAISE(ABORT,'unit requires current claim'); END;

CREATE TRIGGER bot_tool_immediate AFTER INSERT ON tool_journal
WHEN NEW.state='dispatched' AND EXISTS(
    SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN
    INSERT INTO assignment_attempt
      SELECT owner_id,space_id,assignment_id,generation,'tool',NEW.execution_id,0,NEW.request_hash
      FROM bot_live_claim WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id;
    SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'tool requires current claim') END;
END;

-- Project-local invalidation. The empty view is an insertion target, not
-- an extra stream. No trigger on console_heads or console_changes itself.
CREATE VIEW bot_reset(owner_id,space_id) AS SELECT owner_id,space_id FROM console_heads WHERE 0;
CREATE TRIGGER bot_reset_project INSTEAD OF INSERT ON bot_reset
WHEN NEW.owner_id=(SELECT owner_id FROM personal_home)
BEGIN
    UPDATE console_heads SET head=head+1,auth_epoch=auth_epoch+1,trimmed_through=max(trimmed_through,head+1-10000)
      WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id;
    SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'missing console head') END;
    INSERT INTO console_changes SELECT owner_id,space_id,head,NULL,'reset'
      FROM console_heads WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id;
    DELETE FROM console_changes WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
      AND seq<=(SELECT trimmed_through FROM console_heads WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id);
END;
-- Keys cannot change. Read tombstones for historical assignments even when
-- the current binding has been removed. A new revision alone never rebinds.
CREATE TRIGGER bot_profile_reset AFTER UPDATE OF label,status ON bot_profile
WHEN OLD.label<>NEW.label OR OLD.status<>NEW.status
BEGIN
    INSERT INTO bot_reset
    SELECT owner_id,space_id FROM bot_binding WHERE owner_id=NEW.owner_id AND bot_id=NEW.bot_id AND status<>'revoked'
    UNION SELECT owner_id,space_id FROM assignment WHERE owner_id=NEW.owner_id AND bot_id=NEW.bot_id;
END;
CREATE TRIGGER bot_binding_add_reset AFTER INSERT ON bot_binding
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_binding_change_reset AFTER UPDATE ON bot_binding
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_assignment_reset AFTER INSERT ON assignment
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_claim_reset AFTER INSERT ON assignment_claim
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;

-- A formal model source and its owner/project/session are immutable. The
-- input message cannot be edited or deleted. Its loss of permission is
-- signaled by the original session triggers and the permit/receipt below.
CREATE TRIGGER bot_model_reset AFTER UPDATE ON tasks
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND task_id=NEW.task_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_text_reset AFTER UPDATE OF grant_revision ON personal_text
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND task_id=NEW.task_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_inference_reset AFTER UPDATE ON personal_inference
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND task_id=NEW.task_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_permit_reset AFTER UPDATE ON model_access
BEGIN
    INSERT INTO bot_reset SELECT DISTINCT owner_id,space_id FROM assignment
      WHERE kind='bot_model' AND (owner_id,space_id,session_id) IN
         ((OLD.owner_id,OLD.space_id,OLD.session_id),(NEW.owner_id,NEW.space_id,NEW.session_id));
END;
CREATE TRIGGER bot_permit_remove_reset AFTER DELETE ON model_access
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=OLD.owner_id AND space_id=OLD.space_id
            AND session_id=OLD.session_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(OLD.owner_id,OLD.space_id); END;
CREATE TRIGGER bot_permit_add_reset AFTER INSERT ON model_access
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND session_id=NEW.session_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_attempt_reset AFTER INSERT ON assignment_attempt
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_round_reset AFTER UPDATE ON api_rounds
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND task_id=NEW.task_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
CREATE TRIGGER bot_journal_reset AFTER UPDATE ON tool_journal
WHEN EXISTS(SELECT 1 FROM assignment WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
            AND task_id=NEW.task_id AND kind='bot_model')
BEGIN INSERT INTO bot_reset VALUES(NEW.owner_id,NEW.space_id); END;
