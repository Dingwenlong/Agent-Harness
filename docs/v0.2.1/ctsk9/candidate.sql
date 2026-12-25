-- Offline proposal, applied by candidate.py in a transaction with FK and
-- recursive triggers enabled. No receipts or permissions are backfilled.
-- owner_id + space_id is P within the authenticated physical database.
CREATE UNIQUE INDEX history_request ON personal_inference
    (owner_id,space_id,task_id,config_revision,model,request_digest);
CREATE UNIQUE INDEX history_completion ON personal_inference(owner_id,space_id,task_id,status);
CREATE UNIQUE INDEX history_result ON tasks(owner_id,space_id,task_id,result_ref);

-- Deferred reverse links prevent committing an operation without its effect.
CREATE TABLE history_operations(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    registration_id TEXT NOT NULL CHECK(length(registration_id) BETWEEN 1 AND 128),
    action TEXT NOT NULL CHECK(action IN ('policy','send')),
    op_key TEXT NOT NULL CHECK(length(op_key) BETWEEN 1 AND 128),
    op_ref TEXT NOT NULL UNIQUE CHECK(length(op_ref)=32 AND op_ref NOT GLOB '*[^0-9a-f]*'),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64 AND request_digest NOT GLOB '*[^0-9a-f]*'),
    expected_revision INTEGER NOT NULL CHECK(expected_revision>=0),
    result_ref TEXT NOT NULL,
    policy_ref TEXT GENERATED ALWAYS AS (CASE action WHEN 'policy' THEN op_ref END) STORED,
    send_ref TEXT GENERATED ALWAYS AS (CASE action WHEN 'send' THEN op_ref END) STORED,
    PRIMARY KEY(owner_id,space_id,registration_id,action,op_key),
    UNIQUE(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,space_id,policy_ref) REFERENCES history_policy(owner_id,space_id,op_ref)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,send_ref) REFERENCES history_attempts(owner_id,space_id,op_ref)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- Every edit advances CAS. Only a reduction of the relevant right revokes
-- previously frozen grants. The project read ceiling is tracked separately.
CREATE TABLE history_policy(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, op_ref TEXT NOT NULL,
    recipient TEXT NOT NULL CHECK(length(recipient)=64 AND recipient NOT GLOB '*[^0-9a-f]*'),
    subject_kind TEXT NOT NULL CHECK(subject_kind IN ('project','source','target')),
    subject_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),
    epoch INTEGER NOT NULL CHECK(epoch BETWEEN 1 AND revision),
    read_scope TEXT NOT NULL CHECK(read_scope IN ('none','session','project')),
    future_scope TEXT NOT NULL CHECK(future_scope IN ('none','session','project')),
    cross_session INTEGER NOT NULL CHECK(cross_session IN (0,1)),
    disclosure_version INTEGER NOT NULL CHECK(disclosure_version=1),
    session_ref TEXT GENERATED ALWAYS AS (CASE WHEN subject_kind<>'project' THEN subject_id END) STORED,
    CHECK(subject_kind<>'project' OR subject_id=space_id),
    CHECK(cross_session=1 OR (read_scope<>'project' AND future_scope<>'project')),
    PRIMARY KEY(owner_id,space_id,recipient,subject_kind,subject_id,revision),
    UNIQUE(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id,op_ref) REFERENCES history_operations(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id,session_ref) REFERENCES session_heads(owner_id,space_id,session_id)
) STRICT;

CREATE TRIGGER history_policy_cas BEFORE INSERT ON history_policy
WHEN NOT EXISTS (
    SELECT 1 FROM history_operations o WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id
      AND o.op_ref=NEW.op_ref AND o.action='policy' AND o.expected_revision=NEW.revision-1
      AND o.result_ref=ctsk9_sha256(json_array(NEW.recipient,NEW.subject_kind,NEW.subject_id,NEW.revision))
      AND o.expected_revision=coalesce((SELECT max(revision) FROM history_policy p
        WHERE p.owner_id=o.owner_id AND p.space_id=o.space_id AND p.recipient=NEW.recipient
          AND p.subject_kind=NEW.subject_kind AND p.subject_id=NEW.subject_id),0))
OR NEW.epoch<>coalesce((SELECT p.epoch + CASE WHEN NEW.subject_kind='target'
        THEN instr('none session project',NEW.read_scope)<instr('none session project',p.read_scope)
        ELSE instr('none session project',NEW.future_scope)<instr('none session project',p.future_scope) END
    FROM history_policy p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
      AND p.recipient=NEW.recipient AND p.subject_kind=NEW.subject_kind
      AND p.subject_id=NEW.subject_id AND p.revision=NEW.revision-1),1)
BEGIN SELECT RAISE(ABORT,'stale history policy'); END;

CREATE VIEW history_current AS SELECT p.* FROM history_policy p
WHERE NOT EXISTS (SELECT 1 FROM history_policy n
    WHERE n.owner_id=p.owner_id AND n.space_id=p.space_id AND n.recipient=p.recipient
      AND n.subject_kind=p.subject_kind AND n.subject_id=p.subject_id AND n.revision>p.revision);

CREATE TABLE history_attempts(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    op_ref TEXT NOT NULL, session_id TEXT NOT NULL,
    draft_revision INTEGER NOT NULL CHECK(draft_revision>0),
    tail_position INTEGER NOT NULL CHECK(tail_position>=0),
    tail_version INTEGER NOT NULL CHECK(tail_version>=0 AND (tail_position=0)=(tail_version=0)),
    recipient TEXT NOT NULL, account_ref TEXT NOT NULL CHECK(length(account_ref)=64 AND account_ref NOT GLOB '*[^0-9a-f]*'),
    auth_epoch INTEGER NOT NULL CHECK(auth_epoch>0),
    config_revision INTEGER NOT NULL CHECK(config_revision>0), model TEXT NOT NULL,
    network_digest TEXT NOT NULL CHECK(length(network_digest)=64 AND network_digest NOT GLOB '*[^0-9a-f]*'),
    preference_digest TEXT NOT NULL CHECK(length(preference_digest)=64 AND preference_digest NOT GLOB '*[^0-9a-f]*'),
    project_epoch INTEGER NOT NULL, target_epoch INTEGER NOT NULL, source_epoch INTEGER NOT NULL,
    read_scope TEXT NOT NULL CHECK(read_scope IN ('none','session','project')),
    future_scope TEXT NOT NULL CHECK(future_scope IN ('none','session','project')),
    assembly_version INTEGER NOT NULL CHECK(assembly_version=1),
    source_count INTEGER NOT NULL CHECK(source_count BETWEEN 0 AND 256),
    manifest_digest TEXT NOT NULL CHECK(length(manifest_digest)=64 AND manifest_digest NOT GLOB '*[^0-9a-f]*'),
    wire_digest TEXT NOT NULL CHECK(length(wire_digest)=64 AND wire_digest NOT GLOB '*[^0-9a-f]*'),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64 AND request_digest NOT GLOB '*[^0-9a-f]*'),
    approval_digest TEXT NOT NULL CHECK(length(approval_digest)=64 AND approval_digest NOT GLOB '*[^0-9a-f]*'),
    CHECK(read_scope<>'none' OR source_count=0),
    CHECK(source_count>0 OR future_scope<>'none'),
    PRIMARY KEY(owner_id,space_id,task_id), UNIQUE(owner_id,space_id,op_ref),
    UNIQUE(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,op_ref) REFERENCES history_operations(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES personal_text(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id,session_id) REFERENCES tasks(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,task_id,config_revision,model,request_digest)
        REFERENCES personal_inference(owner_id,space_id,task_id,config_revision,model,request_digest)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- Count just project read reductions in the immutable chain. Adding this
-- monotone count to the target epoch preserves the three frozen counters.
CREATE VIEW history_project AS
SELECT p.*,(SELECT count(*) FROM history_policy n
    JOIN history_policy b USING(owner_id,space_id,recipient,subject_kind,subject_id)
    WHERE n.owner_id=p.owner_id AND n.space_id=p.space_id AND n.recipient=p.recipient
      AND n.subject_kind='project' AND n.subject_id=p.space_id AND n.revision=b.revision+1
      AND instr('none session project',n.read_scope)<instr('none session project',b.read_scope)
    ) AS read_revocations
FROM history_current p WHERE p.subject_kind='project';

CREATE VIEW history_permissions AS
SELECT p.owner_id,p.space_id,p.recipient,s.subject_id AS session_id,
       p.epoch AS project_epoch,t.epoch+p.read_revocations AS target_epoch,s.epoch AS source_epoch,
       p.read_scope AS project_read,p.future_scope AS project_future,
       t.read_scope AS target_read,s.future_scope AS source_future
FROM history_project p JOIN history_current t USING(owner_id,space_id,recipient)
JOIN history_current s USING(owner_id,space_id,recipient)
WHERE p.subject_kind='project' AND s.subject_kind='source' AND t.subject_kind='target'
  AND s.subject_id=t.subject_id;

CREATE TRIGGER history_preauthorize BEFORE INSERT ON history_attempts
WHEN NEW.recipient IS NOT ctsk9_sha256(json_array('chatgpt_plan','openai.responses',NEW.account_ref,NEW.auth_epoch))
OR EXISTS (SELECT 1 FROM personal_inference i WHERE i.owner_id=NEW.owner_id AND i.task_id=NEW.task_id)
OR NOT EXISTS (
    SELECT 1 FROM history_operations o JOIN personal_text b USING(owner_id,space_id)
    JOIN tasks t USING(owner_id,space_id,task_id,session_id)
    JOIN history_permissions h USING(owner_id,space_id,session_id)
    WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id AND o.op_ref=NEW.op_ref
      AND o.action='send' AND o.result_ref=NEW.task_id AND o.expected_revision=NEW.draft_revision
      AND t.task_id=NEW.task_id AND t.session_id=NEW.session_id AND t.state='blocked'
      AND json_extract(t.budget_json,'$.max_model_attempts')=1
      AND json_extract(t.budget_json,'$.request_digest')=NEW.request_digest
      AND json_type(t.budget_json,'$.project_permit') IS NULL
      AND json_type(t.budget_json,'$.team') IS NULL AND json_type(t.budget_json,'$.decision_for') IS NULL
      AND h.recipient=NEW.recipient AND h.project_epoch=NEW.project_epoch
      AND h.source_epoch=NEW.source_epoch AND h.target_epoch=NEW.target_epoch
      AND (NEW.read_scope='none' OR
        (h.project_read IN (NEW.read_scope,'project') AND h.target_read IN (NEW.read_scope,'project')))
      AND (NEW.future_scope='none' OR
        (h.project_future IN (NEW.future_scope,'project') AND h.source_future IN (NEW.future_scope,'project'))))
BEGIN SELECT RAISE(ABORT,'history preauthorization'); END;

-- Same-transaction binding: insert while the model is running, before a NEW
-- session_turn. Deferred FK checks require the exact completion by commit.
CREATE TABLE history_turns(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    session_id TEXT NOT NULL, position INTEGER NOT NULL CHECK(position>0),
    version INTEGER NOT NULL CHECK(version=1), input_message_id TEXT NOT NULL,
    input_digest TEXT NOT NULL CHECK(length(input_digest)=64 AND input_digest NOT GLOB '*[^0-9a-f]*'),
    output_digest TEXT NOT NULL CHECK(length(output_digest)=64 AND output_digest NOT GLOB '*[^0-9a-f]*'),
    result_ref TEXT NOT NULL CHECK(length(result_ref)=64 AND result_ref NOT GLOB '*[^0-9a-f]*'),
    status TEXT NOT NULL DEFAULT 'completed' CHECK(status='completed'),
    PRIMARY KEY(owner_id,space_id,task_id),
    UNIQUE(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,task_id,session_id)
        REFERENCES history_attempts(owner_id,space_id,task_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id,position,version)
        REFERENCES session_turns(owner_id,space_id,session_id,position,version)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,task_id,status)
        REFERENCES personal_inference(owner_id,space_id,task_id,status)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,task_id,result_ref)
        REFERENCES tasks(owner_id,space_id,task_id,result_ref)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE history_sources(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, consumer_task TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 256),
    source_task TEXT NOT NULL CHECK(source_task<>consumer_task),
    role TEXT NOT NULL CHECK(role IN ('user','assistant')),
    start_u16 INTEGER NOT NULL CHECK(start_u16>=0), end_u16 INTEGER NOT NULL,
    fragment_digest TEXT NOT NULL CHECK(length(fragment_digest)=64 AND fragment_digest NOT GLOB '*[^0-9a-f]*'),
    source_epoch INTEGER NOT NULL CHECK(source_epoch>0),
    selection TEXT NOT NULL CHECK(selection IN ('manual','previous','recent','project')),
    CHECK(end_u16>start_u16 AND end_u16-start_u16<=4096),
    PRIMARY KEY(owner_id,space_id,consumer_task,ordinal),
    UNIQUE(owner_id,space_id,consumer_task,source_task,role,start_u16,end_u16),
    FOREIGN KEY(owner_id,space_id,consumer_task) REFERENCES history_attempts(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,source_task) REFERENCES history_turns(owner_id,space_id,task_id)
) STRICT;
CREATE INDEX history_dependents ON history_sources(owner_id,space_id,source_task,consumer_task);

-- Evaluate the same live grants at claim, at settlement and for each ancestor.
-- A project policy or dispatch revision invalidates the previous permit even
-- while model_access still stores it. Mirror cloud::permit's digest of the
-- current tuple; the caller also checks the typed profile with cloud::allowed.
CREATE VIEW history_origin AS
SELECT a.*, (a.target_epoch=p.target_epoch AND (a.read_scope='none' OR
    (p.project_read IN (a.read_scope,'project') AND p.target_read IN (a.read_scope,'project')))) AS read_live
FROM history_attempts a
JOIN history_permissions p USING(owner_id,space_id,session_id,recipient,project_epoch,source_epoch)
JOIN visible_sessions h USING(owner_id,space_id,session_id)
JOIN sessions x USING(owner_id,space_id,session_id)
JOIN model_access m USING(owner_id,space_id,session_id)
JOIN personal_text b USING(owner_id,space_id,session_id,task_id)
JOIN messages u USING(owner_id,space_id,session_id,message_id)
JOIN tasks t USING(owner_id,space_id,session_id,task_id)
JOIN submission_gates g USING(owner_id,space_id)
LEFT JOIN task_profiles r ON r.owner_id=a.owner_id AND r.space_id=a.space_id
  AND r.revision=(SELECT max(n.revision) FROM task_profiles n
                  WHERE n.owner_id=a.owner_id AND n.space_id=a.space_id)
WHERE h.archived=0 AND m.permit=a.network_digest AND b.grant_revision=1
  AND (a.future_scope='none' OR (p.project_future IN (a.future_scope,'project')
       AND p.source_future IN (a.future_scope,'project')))
  AND x.privacy_mode='sync_to_platform' AND g.enabled=1
  AND (r.revision IS NULL OR (json_type(r.policy,'$.no_model')='false'
       AND json_extract(r.policy,'$.required')=''))
  AND m.permit=ctsk9_sha256(json_array(a.owner_id,a.space_id,a.session_id,coalesce(r.revision,1),g.generation))
  AND u.revision=1 AND u.deleted_at_ms IS NULL AND json_extract(u.body_json,'$.text')=t.goal
  AND u.privacy_mode='sync_to_platform' AND t.privacy_mode=u.privacy_mode;

-- A consumer still needs its frozen read grant. Its own read settings do
-- not revoke the independent permission to use this turn as a source.
CREATE VIEW history_live AS SELECT * FROM history_origin WHERE read_live;

CREATE VIEW history_ready AS
SELECT a.* FROM history_live a JOIN session_heads h USING(owner_id,space_id,session_id)
JOIN tasks b USING(owner_id,space_id,session_id,task_id)
WHERE a.draft_revision=h.generation
  AND json_extract(h.draft,'$.goal')=b.goal
  AND (a.tail_position,a.tail_version)=(SELECT coalesce(max(position),0),
      coalesce(max(version) FILTER (WHERE position=a.tail_position),0)
      FROM session_turns t WHERE t.owner_id=a.owner_id AND t.space_id=a.space_id AND t.session_id=a.session_id);

CREATE VIEW history_eligible AS
SELECT a.*,v.goal,v.response FROM history_origin a
JOIN history_turns b USING(owner_id,space_id,session_id,task_id)
JOIN session_turns v USING(owner_id,space_id,session_id,position,version)
JOIN personal_inference i ON i.owner_id=a.owner_id AND i.space_id=a.space_id AND i.task_id=a.task_id
JOIN tasks t ON t.owner_id=i.owner_id AND t.space_id=i.space_id AND t.task_id=i.task_id
WHERE i.status='completed' AND i.answer=v.response AND t.goal=v.goal AND t.result_ref=b.result_ref
  AND b.result_ref=ctsk9_sha256(json_array(i.task_id,i.answer))
  AND a.future_scope<>'none' AND v.task_id IS NULL AND v.refs='[]'
  AND ((t.state='needs_review' AND t.outcome='pending') OR (t.state='completed' AND t.outcome='accepted'))
  AND NOT EXISTS (SELECT 1 FROM session_turns n WHERE n.owner_id=v.owner_id AND n.space_id=v.space_id
    AND n.session_id=v.session_id AND n.position=v.position AND n.version>v.version);

-- A fragment is only accepted between claim and inference. The ledger locks
-- the group at its declared count, in exact order, including position and role.
CREATE TRIGGER history_segment BEFORE INSERT ON history_sources
WHEN EXISTS (SELECT 1 FROM personal_inference i WHERE i.owner_id=NEW.owner_id AND i.task_id=NEW.consumer_task)
OR NEW.ordinal<>(SELECT count(*)+1 FROM history_sources e WHERE e.owner_id=NEW.owner_id
    AND e.space_id=NEW.space_id AND e.consumer_task=NEW.consumer_task)
OR NOT EXISTS (
    SELECT 1 FROM history_ready a JOIN history_eligible b USING(owner_id,space_id,recipient)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.consumer_task
      AND b.task_id=NEW.source_task AND b.source_epoch=NEW.source_epoch AND NEW.ordinal<=a.source_count
      AND NEW.fragment_digest=ctsk9_sha256(ctsk9_slice(
          CASE NEW.role WHEN 'user' THEN b.goal ELSE b.response END,NEW.start_u16,NEW.end_u16)))
BEGIN SELECT RAISE(ABORT,'invalid history segment'); END;

-- Re-evaluate the complete chain against the FINAL target. A child can only
-- point to a completed, earlier source. UNION deduplicates shared ancestors
-- per depth. A cycle reaches the depth cap and fails closed.
CREATE VIEW history_frozen AS
SELECT a.* FROM history_ready a
WHERE a.source_count=(SELECT count(*) FROM history_sources s WHERE s.owner_id=a.owner_id
  AND s.space_id=a.space_id AND s.consumer_task=a.task_id)
AND a.manifest_digest=(SELECT ctsk9_sha256(json_group_array(json_array(s.ordinal,s.source_task,
    s.role,s.start_u16,s.end_u16,s.fragment_digest,s.source_epoch,s.selection) ORDER BY s.ordinal))
  FROM history_sources s WHERE s.owner_id=a.owner_id AND s.space_id=a.space_id AND s.consumer_task=a.task_id)
AND (WITH RECURSIVE upstream(task_id,depth) AS (
    SELECT source_task,1 FROM history_sources WHERE owner_id=a.owner_id AND space_id=a.space_id
      AND consumer_task=a.task_id
    UNION
    SELECT s.source_task,u.depth+1 FROM upstream u JOIN history_sources s ON s.consumer_task=u.task_id
      AND s.owner_id=a.owner_id AND s.space_id=a.space_id WHERE u.depth<=16
    LIMIT 4097)
  SELECT count(DISTINCT u.task_id)<=256 AND count(*)<=4096
    AND count(*) FILTER (WHERE u.depth>16 OR b.task_id IS NULL OR
      (a.future_scope='project' AND b.future_scope<>'project') OR
      (b.session_id<>a.session_id AND (a.read_scope<>'project' OR b.future_scope<>'project')))=0
  FROM upstream u LEFT JOIN history_eligible b ON b.owner_id=a.owner_id AND b.space_id=a.space_id
    AND b.task_id=u.task_id AND b.recipient=a.recipient);

-- serde_json::Value (without preserve_order) sorts object keys. The NEW
-- scope must survive parsing and reserialization into evidence_json.
CREATE TRIGGER history_scope BEFORE INSERT ON personal_inference
WHEN (json_extract(NEW.scope_json,'$.privacy_mode')='conversation_reuse_v1'
    OR EXISTS (SELECT 1 FROM history_attempts a WHERE a.owner_id=NEW.owner_id AND a.task_id=NEW.task_id))
AND NOT EXISTS (
    SELECT 1 FROM history_frozen a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
      AND a.task_id=NEW.task_id AND a.config_revision=NEW.config_revision AND a.model=NEW.model
      AND a.request_digest=NEW.request_digest AND CASE WHEN a.future_scope='none' THEN
        json_extract(NEW.scope_json,'$.privacy_mode')='local_only'
      ELSE NEW.scope_json=json_object('approval_digest',a.approval_digest,'owner_id',a.owner_id,
        'privacy_mode','conversation_reuse_v1','request_digest',a.request_digest,
        'session_id',a.session_id,'space_id',a.space_id,'task_id',a.task_id) END)
BEGIN SELECT RAISE(ABORT,'history scope or manifest mismatch'); END;

CREATE TRIGGER history_channel BEFORE UPDATE OF budget_json ON tasks
WHEN EXISTS (SELECT 1 FROM history_attempts a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
  AND a.task_id=NEW.task_id AND (
    json_extract(NEW.budget_json,'$.attempts.'||a.task_id||'.channel') IS NOT 'chatgpt_plan' OR
    json_extract(NEW.budget_json,'$.attempts.'||a.task_id||'.provider') IS NOT 'openai' OR
    json_extract(NEW.budget_json,'$.attempts.'||a.task_id||'.auth_method') IS NOT 'chatgpt_oauth' OR
    json_extract(NEW.budget_json,'$.attempts.'||a.task_id||'.config_revision') IS NOT a.config_revision OR
    (OLD.state='blocked' AND json_extract(NEW.budget_json,'$.attempts.'||a.task_id||'.dispatch') IS NOT 'may_have_sent')))
BEGIN SELECT RAISE(ABORT,'invalid history route'); END;

CREATE TRIGGER history_evidence BEFORE UPDATE ON tasks
WHEN NEW.state='needs_review' AND EXISTS (
    SELECT 1 FROM history_attempts a JOIN personal_inference i USING(owner_id,space_id,task_id)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.task_id
      AND (json_extract(NEW.evidence_json,'$[0].kind') IS NOT 'text' OR
           json_extract(NEW.evidence_json,'$[0].result_ref') IS NOT NEW.result_ref OR
           json_type(NEW.evidence_json,'$[0].scope') IS NOT 'object' OR
           json_extract(NEW.evidence_json,'$[0].scope') IS NOT i.scope_json OR
           NEW.result_ref IS NOT ctsk9_sha256(json_array(NEW.task_id,i.answer))))
BEGIN SELECT RAISE(ABORT,'invalid history evidence'); END;

CREATE TRIGGER history_bind BEFORE INSERT ON history_turns
WHEN NOT EXISTS (
    SELECT 1 FROM history_frozen a JOIN personal_inference i USING(owner_id,space_id,task_id)
    JOIN personal_text p USING(owner_id,space_id,task_id,session_id)
    JOIN tasks t USING(owner_id,space_id,task_id,session_id)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.task_id
      AND a.session_id=NEW.session_id AND a.tail_position+1=NEW.position AND a.future_scope<>'none'
      AND t.state='running' AND i.status='running' AND NEW.input_message_id=p.message_id
      AND NEW.input_digest=ctsk9_sha256(t.goal))
BEGIN SELECT RAISE(ABORT,'invalid history settlement'); END;

CREATE TRIGGER history_answer BEFORE UPDATE ON personal_inference
WHEN EXISTS (SELECT 1 FROM history_turns b WHERE b.owner_id=NEW.owner_id AND b.space_id=NEW.space_id
  AND b.task_id=NEW.task_id AND (NEW.status<>'completed' OR b.output_digest IS NOT ctsk9_sha256(NEW.answer)
    OR b.result_ref IS NOT ctsk9_sha256(json_array(NEW.task_id,NEW.answer))))
BEGIN SELECT RAISE(ABORT,'history answer mismatch'); END;

CREATE TRIGGER history_visible_turn BEFORE INSERT ON session_turns
WHEN EXISTS (SELECT 1 FROM history_turns b WHERE b.owner_id=NEW.owner_id AND b.space_id=NEW.space_id
  AND b.session_id=NEW.session_id AND b.position=NEW.position AND b.version=NEW.version
  AND (NEW.task_id IS NOT NULL OR NEW.refs<>'[]' OR b.input_digest IS NOT ctsk9_sha256(NEW.goal)
    OR b.output_digest IS NOT ctsk9_sha256(NEW.response)))
BEGIN SELECT RAISE(ABORT,'history turn mismatch'); END;

-- A revision is appended; removal of a later version could resurrect an
-- earlier reference. No in-place updates or deletes at a bound position.
CREATE TRIGGER history_keep_position BEFORE DELETE ON session_turns
WHEN EXISTS (SELECT 1 FROM history_turns b WHERE b.owner_id=OLD.owner_id AND b.space_id=OLD.space_id
    AND b.session_id=OLD.session_id AND b.position=OLD.position)
BEGIN SELECT RAISE(ABORT,'bound history position'); END;
CREATE TRIGGER history_fixed_position BEFORE UPDATE ON session_turns
WHEN EXISTS (SELECT 1 FROM history_turns b WHERE
    (b.owner_id,b.space_id,b.session_id,b.position) IN (
      (OLD.owner_id,OLD.space_id,OLD.session_id,OLD.position),
      (NEW.owner_id,NEW.space_id,NEW.session_id,NEW.position)))
BEGIN SELECT RAISE(ABORT,'bound history position'); END;

-- Revoke the session's applicable grants before archiving or altering its
-- network permit. A later opt-in necessarily carries a different epoch.
CREATE VIEW history_enabled AS
SELECT owner_id,space_id,subject_id AS session_id FROM history_current
WHERE subject_kind<>'project' AND (read_scope<>'none' OR future_scope<>'none');
CREATE TRIGGER history_archive BEFORE UPDATE OF archived ON session_heads
WHEN NEW.archived=1 AND OLD.archived=0 AND EXISTS (SELECT 1 FROM history_enabled e
    WHERE e.owner_id=OLD.owner_id AND e.space_id=OLD.space_id AND e.session_id=OLD.session_id)
BEGIN SELECT RAISE(ABORT,'revoke history before archive'); END;
CREATE TRIGGER history_network_change BEFORE UPDATE ON model_access
WHEN EXISTS (SELECT 1 FROM history_enabled e WHERE e.owner_id=OLD.owner_id
    AND e.space_id=OLD.space_id AND e.session_id=OLD.session_id)
BEGIN SELECT RAISE(ABORT,'revoke history before permit change'); END;
CREATE TRIGGER history_network_remove BEFORE DELETE ON model_access
WHEN EXISTS (SELECT 1 FROM history_enabled e WHERE e.owner_id=OLD.owner_id
    AND e.space_id=OLD.space_id AND e.session_id=OLD.session_id)
BEGIN SELECT RAISE(ABORT,'revoke history before permit change'); END;
CREATE TRIGGER history_session_privacy BEFORE UPDATE OF privacy_mode ON sessions
WHEN OLD.privacy_mode='sync_to_platform' AND NEW.privacy_mode<>'sync_to_platform'
  AND EXISTS (SELECT 1 FROM history_enabled e WHERE e.owner_id=OLD.owner_id
    AND e.space_id=OLD.space_id AND e.session_id=OLD.session_id)
BEGIN SELECT RAISE(ABORT,'revoke history before session privacy change'); END;
CREATE TRIGGER history_space_privacy BEFORE UPDATE OF privacy_mode ON spaces
WHEN OLD.privacy_mode='sync_to_platform' AND NEW.privacy_mode<>'sync_to_platform'
  AND EXISTS (SELECT 1 FROM history_current e
    WHERE e.owner_id=OLD.owner_id AND e.space_id=OLD.space_id
      AND (e.read_scope<>'none' OR e.future_scope<>'none'))
BEGIN SELECT RAISE(ABORT,'revoke history before space privacy change'); END;
