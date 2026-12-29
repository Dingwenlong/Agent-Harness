-- CTSK 11 / CTX-07. Install in the existing offline migration transaction.
-- Seal actual original attempts, including failed or zero-source sends. There
-- is no caller-supplied "old version" bit, and no retrospective certificate.
CREATE TABLE history_legacy(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    op_ref TEXT NOT NULL, request_digest TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES history_attempts(owner_id,space_id,task_id)
) STRICT;
INSERT INTO history_legacy SELECT owner_id,space_id,task_id,op_ref,request_digest FROM history_attempts;
CREATE TRIGGER history_seal_insert BEFORE INSERT ON history_legacy
BEGIN SELECT RAISE(ABORT,'sealed history'); END;
CREATE TRIGGER history_seal_update BEFORE UPDATE ON history_legacy
BEGIN SELECT RAISE(ABORT,'sealed history'); END;
CREATE TRIGGER history_seal_delete BEFORE DELETE ON history_legacy
BEGIN SELECT RAISE(ABORT,'sealed history'); END;


-- Old history_eligible predicate with Reader::load's evidence and content
-- checks. Never consult replacement decisions when testing access to A.
CREATE VIEW history_authorized AS
WITH authorized_origin AS MATERIALIZED (SELECT * FROM history_origin)
SELECT a.*,v.goal,v.response,b.position,b.version,b.input_digest,b.output_digest
FROM authorized_origin a JOIN history_turns b USING(owner_id,space_id,session_id,task_id)
JOIN session_turns v USING(owner_id,space_id,session_id,position,version)
JOIN personal_inference i ON i.owner_id=a.owner_id AND i.space_id=a.space_id AND i.task_id=a.task_id
JOIN tasks t ON t.owner_id=i.owner_id AND t.space_id=i.space_id AND t.task_id=i.task_id
JOIN spaces p ON p.owner_id=a.owner_id AND p.space_id=a.space_id
WHERE i.status='completed' AND i.answer=v.response AND t.goal=v.goal AND t.result_ref=b.result_ref
  AND b.result_ref=ctsk9_sha256(json_array(i.task_id,i.answer))
  AND a.future_scope<>'none' AND v.task_id IS NULL AND v.refs='[]'
  AND ((t.state='needs_review' AND t.outcome='pending') OR (t.state='completed' AND t.outcome='accepted'))
  AND NOT EXISTS (SELECT 1 FROM session_turns n WHERE n.owner_id=v.owner_id AND n.space_id=v.space_id
    AND n.session_id=v.session_id AND n.position=v.position AND n.version>v.version)
  AND p.privacy_mode='sync_to_platform'
  AND (EXISTS (SELECT 1 FROM history_legacy e WHERE e.owner_id=a.owner_id AND e.space_id=a.space_id
       AND e.task_id=a.task_id AND e.op_ref=a.op_ref AND e.request_digest=a.request_digest)
    OR EXISTS (SELECT 1 FROM history_proof f WHERE f.owner_id=a.owner_id AND f.space_id=a.space_id
       AND f.task_id=a.task_id AND f.op_ref=a.op_ref AND f.request_digest=a.request_digest))
  AND b.input_digest=ctsk9_sha256(v.goal) AND b.output_digest=ctsk9_sha256(v.response)
  AND v.goal<>'' AND v.response<>'' AND instr(v.goal,char(10,10)||'> ')=0 AND instr(v.response,char(10,10)||'> ')=0
  AND i.scope_json=json_object('approval_digest',a.approval_digest,'owner_id',a.owner_id,
      'privacy_mode','conversation_reuse_v1','request_digest',a.request_digest,
      'session_id',a.session_id,'space_id',a.space_id,'task_id',a.task_id);

-- This closure tests only actual source permissions against the final
-- consumer. The correction graph is independent. Depth one is the first source.
CREATE VIEW history_access AS
WITH permitted AS MATERIALIZED (SELECT * FROM history_authorized)
SELECT a.* FROM permitted a WHERE (
  WITH RECURSIVE upstream(task_id,depth) AS (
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
  FROM upstream u LEFT JOIN permitted b ON b.owner_id=a.owner_id AND b.space_id=a.space_id
    AND b.task_id=u.task_id AND b.recipient=a.recipient);

-- Both anchors are canonical JSON tuples, scoped by owner, space, purpose
-- and recipient. Include immutable role/digest and the actual task + epoch.
-- Local execution status strings are never assistant responses. The task
-- host additionally resolves lifecycle::current and outcomes::readable.
CREATE VIEW history_local_anchor AS
SELECT l.owner_id,l.space_id,l.session_id,'local_only' AS residence,'lookup' AS purpose,
  '' AS recipient,'session' AS future_scope,
  json_array(l.session_id,l.position,l.version,'goal',ctsk9_sha256(l.goal),l.bound_task,
    coalesce(t.revision,l.version)) AS anchor
FROM linked_turns l JOIN visible_sessions h USING(owner_id,space_id,session_id)
JOIN sessions x USING(owner_id,space_id,session_id)
LEFT JOIN tasks t ON t.owner_id=l.owner_id AND t.space_id=l.space_id AND t.task_id=l.bound_task
WHERE h.archived=0 AND l.linked=0 AND l.refs='[]' AND trim(l.goal)<>''
 AND instr(l.goal,char(10,10)||'> ')=0
 AND NOT EXISTS (SELECT 1 FROM history_turns b WHERE b.owner_id=l.owner_id AND b.space_id=l.space_id
    AND b.session_id=l.session_id AND b.position=l.position AND b.version=l.version)
 AND NOT EXISTS (SELECT 1 FROM session_turns n WHERE n.owner_id=l.owner_id AND n.space_id=l.space_id
    AND n.session_id=l.session_id AND n.position=l.position AND n.version>l.version)
 AND ((l.bound_task IS NULL AND x.privacy_mode='local_only') OR
   (t.privacy_mode='local_only' AND t.goal=l.goal AND t.state='completed' AND t.outcome IN ('pending','accepted')
   AND EXISTS (SELECT 1 FROM task_runs r JOIN tool_journal j USING(owner_id,space_id,session_id,task_id,execution_id)
     JOIN messages m ON m.owner_id=r.owner_id AND m.space_id=r.space_id AND m.message_id=r.input_ref
     WHERE r.owner_id=l.owner_id AND r.space_id=l.space_id AND r.session_id=l.session_id AND r.task_id=t.task_id
       AND r.position=l.position AND r.version=l.version AND r.attempt=t.acceptance_revision
       AND m.deleted_at_ms IS NULL AND m.session_id=l.session_id AND m.privacy_mode='local_only'
       AND j.state='completed' AND j.result_hash IS NOT NULL)));

CREATE VIEW history_cloud_anchor AS
SELECT a.*,'sync_to_platform' AS residence,'reference' AS purpose,r.role,json_array(a.session_id,a.position,a.version,
    CASE r.role WHEN 'user' THEN 'goal' ELSE 'response' END,
    CASE r.role WHEN 'user' THEN a.input_digest ELSE a.output_digest END,a.task_id,a.source_epoch) AS anchor
FROM history_access a CROSS JOIN (SELECT 'user' AS role UNION ALL SELECT 'assistant') r;

CREATE VIEW history_anchor AS
SELECT * FROM history_local_anchor
UNION ALL
SELECT owner_id,space_id,session_id,residence,purpose,recipient,future_scope,anchor
FROM history_cloud_anchor;

-- The task host authenticates the person and binds the exact append.
-- A withdrawn decision remains a tombstone; it cannot restore an old fact.
CREATE TABLE history_corrections(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    residence TEXT NOT NULL, purpose TEXT NOT NULL, recipient TEXT NOT NULL,
    original TEXT NOT NULL, replacement TEXT NOT NULL CHECK(replacement<>original),
    revision INTEGER NOT NULL CHECK(revision>0), previous INTEGER NOT NULL CHECK(previous=revision-1),
    decision TEXT NOT NULL CHECK(decision IN ('replace','withdraw')),
    registration_id TEXT NOT NULL CHECK(length(registration_id) BETWEEN 1 AND 128),
    op_key TEXT NOT NULL CHECK(length(op_key) BETWEEN 1 AND 128),
    decision_digest TEXT NOT NULL,
    old_session TEXT GENERATED ALWAYS AS (json_extract(original,'$[0]')) STORED NOT NULL,
    old_pos INTEGER GENERATED ALWAYS AS (json_extract(original,'$[1]')) STORED NOT NULL,
    old_version INTEGER GENERATED ALWAYS AS (json_extract(original,'$[2]')) STORED NOT NULL,
    new_session TEXT GENERATED ALWAYS AS (json_extract(replacement,'$[0]')) STORED NOT NULL,
    new_pos INTEGER GENERATED ALWAYS AS (json_extract(replacement,'$[1]')) STORED NOT NULL,
    new_version INTEGER GENERATED ALWAYS AS (json_extract(replacement,'$[2]')) STORED NOT NULL,
    PRIMARY KEY(owner_id,space_id,residence,purpose,recipient,original,revision),
    UNIQUE(owner_id,space_id,registration_id,op_key),
    FOREIGN KEY(owner_id,space_id,old_session,old_pos,old_version)
        REFERENCES session_turns(owner_id,space_id,session_id,position,version),
    FOREIGN KEY(owner_id,space_id,new_session,new_pos,new_version)
        REFERENCES session_turns(owner_id,space_id,session_id,position,version)
) STRICT;
CREATE INDEX history_replaced_by ON history_corrections(owner_id,space_id,residence,purpose,recipient,replacement);
CREATE TRIGGER correction_fixed BEFORE UPDATE ON history_corrections
BEGIN SELECT RAISE(ABORT,'immutable correction'); END;
CREATE TRIGGER correction_keep BEFORE DELETE ON history_corrections
BEGIN SELECT RAISE(ABORT,'immutable correction'); END;
CREATE VIEW history_heads AS
SELECT d.* FROM history_corrections d WHERE NOT EXISTS (
    SELECT 1 FROM history_corrections n WHERE n.owner_id=d.owner_id AND n.space_id=d.space_id
     AND n.residence=d.residence AND n.purpose=d.purpose AND n.recipient=d.recipient
     AND n.original=d.original AND n.revision>d.revision);

CREATE TRIGGER correction_admit BEFORE INSERT ON history_corrections
WHEN NEW.decision_digest IS NOT ctsk9_sha256(json_array('ctsk11.correction',NEW.owner_id,NEW.space_id,
    NEW.residence,NEW.purpose,NEW.recipient,NEW.original,NEW.replacement,NEW.previous,
    NEW.decision,NEW.registration_id,NEW.op_key))
 OR NEW.previous<>coalesce((SELECT revision FROM history_heads d WHERE d.owner_id=NEW.owner_id
    AND d.space_id=NEW.space_id AND d.residence=NEW.residence AND d.purpose=NEW.purpose
    AND d.recipient=NEW.recipient AND d.original=NEW.original),0)
 OR (NEW.decision='withdraw' AND NOT EXISTS(SELECT 1 FROM history_heads d WHERE d.owner_id=NEW.owner_id
    AND d.space_id=NEW.space_id AND d.residence=NEW.residence AND d.purpose=NEW.purpose
    AND d.recipient=NEW.recipient AND d.original=NEW.original
    AND d.replacement=NEW.replacement AND d.decision='replace'))
 OR NOT EXISTS (WITH anchors AS MATERIALIZED (SELECT * FROM history_anchor)
    SELECT 1 FROM anchors a JOIN anchors b
    USING(owner_id,space_id,residence,purpose,recipient)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.residence=NEW.residence
      AND a.purpose=NEW.purpose AND a.recipient=NEW.recipient AND a.anchor=NEW.original
      AND b.anchor=NEW.replacement AND (a.session_id=b.session_id OR
        (a.future_scope='project' AND b.future_scope='project')))
BEGIN SELECT RAISE(ABORT,'unverified correction'); END;

-- Reverse path includes any earlier ancestors of an amended conclusion.
-- Validate all paths containing the new edge including backwards extensions.
CREATE VIEW history_paths AS
WITH RECURSIVE links(owner_id,space_id,residence,purpose,recipient,original,replacement,depth) AS (
 SELECT owner_id,space_id,residence,purpose,recipient,original,replacement,1 FROM history_heads WHERE decision='replace'
 UNION ALL
 SELECT p.owner_id,p.space_id,p.residence,p.purpose,p.recipient,p.original,h.replacement,p.depth+1
 FROM links p JOIN history_heads h USING(owner_id,space_id,residence,purpose,recipient)
 WHERE h.original=p.replacement AND h.decision='replace' AND p.depth<=16)
SELECT * FROM links;
CREATE TRIGGER correction_limits AFTER INSERT ON history_corrections
WHEN EXISTS (SELECT 1 FROM history_paths WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
    AND residence=NEW.residence AND purpose=NEW.purpose AND recipient=NEW.recipient GROUP BY replacement
    HAVING max(depth)>16 OR count(*)>=256 OR max(original=replacement))
BEGIN SELECT RAISE(ABORT,'invalid correction graph'); END;

-- Reject a broken chain even when the two edited endpoints are still
-- readable. Inspect only paths affected by this append, never unrelated
-- historical tombstones. Keep local lookup independent from model grants.
CREATE TRIGGER correction_path_check AFTER INSERT ON history_corrections
WHEN NEW.decision='replace' AND EXISTS (
 WITH anchors AS MATERIALIZED (SELECT * FROM history_anchor)
 SELECT 1 FROM history_paths p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
   AND p.residence=NEW.residence AND p.purpose=NEW.purpose AND p.recipient=NEW.recipient
   AND (p.original=NEW.original OR p.replacement=NEW.replacement)
   AND (NOT EXISTS (SELECT 1 FROM anchors a WHERE a.owner_id=p.owner_id AND a.space_id=p.space_id
      AND a.residence=p.residence AND a.purpose=p.purpose AND a.recipient=p.recipient AND a.anchor=p.original)
    OR NOT EXISTS (SELECT 1 FROM anchors a WHERE a.owner_id=p.owner_id AND a.space_id=p.space_id
      AND a.residence=p.residence AND a.purpose=p.purpose AND a.recipient=p.recipient AND a.anchor=p.replacement)
    OR EXISTS (SELECT 1 FROM history_heads d WHERE d.owner_id=p.owner_id AND d.space_id=p.space_id
      AND d.residence=p.residence AND d.purpose=p.purpose AND d.recipient=p.recipient
      AND d.original=p.replacement AND d.decision='withdraw')))
BEGIN SELECT RAISE(ABORT,'unverified correction path'); END;

CREATE VIEW history_local_choice AS
WITH anchors AS MATERIALIZED (SELECT * FROM history_local_anchor)
SELECT a.* FROM anchors a
WHERE NOT EXISTS (SELECT 1 FROM history_heads d WHERE d.owner_id=a.owner_id AND d.space_id=a.space_id
   AND d.residence=a.residence AND d.purpose=a.purpose AND d.recipient=a.recipient AND d.original=a.anchor)
 AND NOT EXISTS (SELECT 1 FROM history_paths p WHERE p.owner_id=a.owner_id AND p.space_id=a.space_id
   AND p.residence=a.residence AND p.purpose=a.purpose AND p.recipient=a.recipient
   AND p.replacement=a.anchor AND NOT EXISTS (
    SELECT 1 FROM anchors u WHERE u.owner_id=p.owner_id AND u.space_id=p.space_id AND u.residence=p.residence
     AND u.purpose=p.purpose AND u.recipient=p.recipient AND u.anchor=p.original));

-- A non-optional obligation is emitted by the engine, not by the caller.
CREATE TABLE history_obligation(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    op_ref TEXT NOT NULL, request_digest TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES history_attempts(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id,op_ref,request_digest)
       REFERENCES history_proof(owner_id,space_id,task_id,op_ref,request_digest)
       DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE TRIGGER history_owe AFTER INSERT ON history_attempts
BEGIN
 INSERT INTO history_obligation VALUES(NEW.owner_id,NEW.space_id,NEW.task_id,NEW.op_ref,NEW.request_digest);
END;
CREATE TRIGGER history_debt BEFORE INSERT ON history_obligation
WHEN EXISTS (SELECT 1 FROM history_legacy WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
 OR NOT EXISTS (SELECT 1 FROM history_attempts WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
  AND task_id=NEW.task_id AND op_ref=NEW.op_ref AND request_digest=NEW.request_digest)
BEGIN SELECT RAISE(ABORT,'invalid history obligation'); END;
CREATE TRIGGER history_debt_fixed BEFORE UPDATE ON history_obligation
BEGIN SELECT RAISE(ABORT,'immutable history obligation'); END;
CREATE TRIGGER history_debt_keep BEFORE DELETE ON history_obligation
BEGIN SELECT RAISE(ABORT,'immutable history obligation'); END;

CREATE TABLE history_proof(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    op_ref TEXT NOT NULL, request_digest TEXT NOT NULL,
    recipient TEXT NOT NULL, read_scope TEXT NOT NULL, future_scope TEXT NOT NULL,
    manifest_digest TEXT NOT NULL, wire_digest TEXT NOT NULL, source_count INTEGER NOT NULL,
    proof_digest TEXT NOT NULL CHECK(length(proof_digest)=64 AND proof_digest NOT GLOB '*[^0-9a-f]*'),
    request_base TEXT NOT NULL CHECK(length(request_base)=64 AND request_base NOT GLOB '*[^0-9a-f]*'),
    approval_base TEXT NOT NULL CHECK(length(approval_base)=64 AND approval_base NOT GLOB '*[^0-9a-f]*'),
    PRIMARY KEY(owner_id,space_id,task_id),
    UNIQUE(owner_id,space_id,task_id,op_ref,request_digest),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES history_obligation(owner_id,space_id,task_id)
) STRICT;
CREATE TABLE history_proof_items(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, consumer_task TEXT NOT NULL,
    ordinal INTEGER NOT NULL, item TEXT NOT NULL CHECK(json_valid(item)),
    PRIMARY KEY(owner_id,space_id,consumer_task,ordinal),
    FOREIGN KEY(owner_id,space_id,consumer_task,ordinal)
       REFERENCES history_sources(owner_id,space_id,consumer_task,ordinal),
    FOREIGN KEY(owner_id,space_id,consumer_task) REFERENCES history_proof(owner_id,space_id,task_id)
) STRICT;
CREATE TRIGGER history_proof_fixed BEFORE UPDATE ON history_proof
BEGIN SELECT RAISE(ABORT,'immutable history proof'); END;
CREATE TRIGGER history_proof_keep BEFORE DELETE ON history_proof
BEGIN SELECT RAISE(ABORT,'immutable history proof'); END;
CREATE TRIGGER history_item_fixed BEFORE UPDATE ON history_proof_items
BEGIN SELECT RAISE(ABORT,'immutable history item'); END;
CREATE TRIGGER history_item_keep BEFORE DELETE ON history_proof_items
BEGIN SELECT RAISE(ABORT,'immutable history item'); END;

-- Withdrawal tombstones only the original. An independent replacement is
-- still selectable, but its incoming generation cannot revert to the state
-- before the correction. Include that generation at each active ancestor.
CREATE VIEW history_incoming AS
SELECT owner_id,space_id,residence,purpose,recipient,replacement AS anchor,count(*) AS generation
FROM history_corrections GROUP BY owner_id,space_id,residence,purpose,recipient,replacement;

CREATE VIEW history_choice AS
WITH anchors AS MATERIALIZED (SELECT * FROM history_cloud_anchor)
SELECT a.*,json_array(a.anchor,0,json((
   SELECT json_group_array(json_array(h.original,h.replacement,h.revision,h.decision_digest,
      coalesce(i.generation,0)) ORDER BY h.original)
   FROM history_paths p JOIN history_heads h USING(owner_id,space_id,residence,purpose,recipient,original)
   LEFT JOIN history_incoming i ON i.owner_id=p.owner_id AND i.space_id=p.space_id AND i.residence=p.residence
     AND i.purpose=p.purpose AND i.recipient=p.recipient AND i.anchor=p.original
   WHERE p.owner_id=a.owner_id AND p.space_id=a.space_id AND p.residence=a.residence AND p.purpose=a.purpose
     AND p.recipient=a.recipient AND p.replacement=a.anchor)),coalesce(g.generation,0)) AS chain
FROM anchors a LEFT JOIN history_incoming g USING(owner_id,space_id,residence,purpose,recipient,anchor)
WHERE NOT EXISTS (SELECT 1 FROM history_heads d WHERE d.owner_id=a.owner_id AND d.space_id=a.space_id
   AND d.residence=a.residence AND d.purpose=a.purpose AND d.recipient=a.recipient AND d.original=a.anchor)
 AND NOT EXISTS (SELECT 1 FROM history_paths p WHERE p.owner_id=a.owner_id AND p.space_id=a.space_id
   AND p.residence=a.residence AND p.purpose=a.purpose AND p.recipient=a.recipient
   AND p.replacement=a.anchor AND NOT EXISTS (
    SELECT 1 FROM anchors u WHERE u.owner_id=p.owner_id AND u.space_id=p.space_id AND u.residence=p.residence
     AND u.purpose=p.purpose AND u.recipient=p.recipient AND u.anchor=p.original));

CREATE VIEW history_item_expected AS
SELECT s.*,a.recipient,json_array(s.ordinal,s.source_task,s.role,s.start_u16,s.end_u16,
   s.fragment_digest,s.source_epoch,s.selection,json(b.chain)) AS item
FROM history_sources s JOIN history_attempts a ON a.owner_id=s.owner_id AND a.space_id=s.space_id
 AND a.task_id=s.consumer_task
JOIN history_choice b ON b.owner_id=s.owner_id AND b.space_id=s.space_id AND b.task_id=s.source_task
 AND b.role=s.role AND b.recipient=a.recipient AND b.source_epoch=s.source_epoch;

-- Only answers derive content from a turn's sources. Stop at a user
-- message, including in nested chains. history_access still checks every
-- ancestor's authority for both roles. Only the exact A -> B decision
-- can excuse a superseded A used in B's answer.
CREATE VIEW history_eligible AS
WITH choices AS MATERIALIZED (SELECT * FROM history_choice)
SELECT c.* FROM choices c WHERE NOT EXISTS (
 WITH RECURSIVE edges(parent,ordinal,child,role) AS (
   SELECT c.task_id,ordinal,source_task,role FROM history_sources
    WHERE c.role='assistant' AND owner_id=c.owner_id AND space_id=c.space_id AND consumer_task=c.task_id
   UNION
   SELECT e.child,s.ordinal,s.source_task,s.role FROM edges e JOIN history_sources s
    ON e.role='assistant' AND s.owner_id=c.owner_id AND s.space_id=c.space_id AND s.consumer_task=e.child)
 SELECT 1 FROM edges e
 JOIN history_sources s ON s.owner_id=c.owner_id AND s.space_id=c.space_id
    AND s.consumer_task=e.parent AND s.ordinal=e.ordinal
 LEFT JOIN choices m ON m.owner_id=c.owner_id AND m.space_id=c.space_id AND m.residence=c.residence
    AND m.purpose=c.purpose AND m.recipient=c.recipient
    AND m.task_id=e.child AND m.role=e.role AND m.source_epoch=s.source_epoch
 LEFT JOIN history_proof_items i ON i.owner_id=c.owner_id AND i.space_id=c.space_id
    AND i.consumer_task=e.parent AND i.ordinal=e.ordinal
 LEFT JOIN history_legacy l ON l.owner_id=c.owner_id AND l.space_id=c.space_id AND l.task_id=e.parent
 WHERE (m.chain IS NULL OR (l.task_id IS NULL AND json_extract(i.item,'$[8]') IS NOT m.chain)
    OR (l.task_id IS NOT NULL AND m.chain IS NOT json_array(m.anchor,0,json('[]'),0)))
 AND NOT EXISTS (SELECT 1 FROM history_heads h WHERE h.owner_id=c.owner_id AND h.space_id=c.space_id
    AND h.residence=c.residence AND h.purpose=c.purpose AND h.recipient=c.recipient AND h.decision='replace'
    AND json_extract(h.original,'$[5]')=e.child AND json_extract(h.replacement,'$[5]')=e.parent
    AND json_extract(h.original,'$[3]')=CASE e.role WHEN 'user' THEN 'goal' ELSE 'response' END
    AND json_extract(h.replacement,'$[3]')='response'));

CREATE TRIGGER history_segment BEFORE INSERT ON history_sources
WHEN EXISTS (SELECT 1 FROM personal_inference i WHERE i.owner_id=NEW.owner_id AND i.task_id=NEW.consumer_task)
 OR EXISTS (SELECT 1 FROM history_proof p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id AND p.task_id=NEW.consumer_task)
 OR NEW.ordinal<>(SELECT count(*)+1 FROM history_sources e WHERE e.owner_id=NEW.owner_id
   AND e.space_id=NEW.space_id AND e.consumer_task=NEW.consumer_task)
 OR NOT EXISTS (
    SELECT 1 FROM history_ready a JOIN history_eligible b USING(owner_id,space_id,recipient)
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.consumer_task
      AND b.task_id=NEW.source_task AND b.role=NEW.role AND b.source_epoch=NEW.source_epoch AND NEW.ordinal<=a.source_count
      AND NEW.fragment_digest=ctsk9_sha256(ctsk9_slice(
          CASE NEW.role WHEN 'user' THEN b.goal ELSE b.response END,NEW.start_u16,NEW.end_u16)))
BEGIN SELECT RAISE(ABORT,'invalid history segment'); END;

-- Keep format 1, wrap the existing preimages in a new version domain.
-- The operation, task budget, proof and attempt must agree on the result.
CREATE TRIGGER history_prove BEFORE INSERT ON history_proof
WHEN EXISTS (SELECT 1 FROM personal_inference WHERE owner_id=NEW.owner_id AND task_id=NEW.task_id)
 OR NOT EXISTS (SELECT 1 FROM history_attempts a JOIN history_obligation d
    USING(owner_id,space_id,task_id,op_ref,request_digest)
    JOIN history_operations o USING(owner_id,space_id,op_ref,request_digest)
   WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.task_id
   AND a.op_ref=NEW.op_ref AND a.request_digest=NEW.request_digest
   AND a.recipient=NEW.recipient AND a.read_scope=NEW.read_scope AND a.future_scope=NEW.future_scope
   AND a.manifest_digest=NEW.manifest_digest AND a.wire_digest=NEW.wire_digest AND a.source_count=NEW.source_count
   AND a.source_count=(SELECT count(*) FROM history_sources WHERE owner_id=a.owner_id AND space_id=a.space_id
      AND consumer_task=a.task_id)
   AND a.request_digest=ctsk9_sha256(json_array('ctsk11.request',NEW.request_base,a.owner_id,a.space_id,
     a.session_id,a.recipient,a.read_scope,a.future_scope,a.manifest_digest,a.wire_digest,a.source_count,NEW.proof_digest))
   AND a.approval_digest=ctsk9_sha256(json_array('ctsk11.approval',NEW.approval_base,a.request_digest,NEW.proof_digest)))
BEGIN SELECT RAISE(ABORT,'invalid history proof'); END;
CREATE TRIGGER history_item_admit BEFORE INSERT ON history_proof_items
WHEN EXISTS (SELECT 1 FROM personal_inference WHERE owner_id=NEW.owner_id AND task_id=NEW.consumer_task)
 OR NOT EXISTS (SELECT 1 FROM history_item_expected e WHERE e.owner_id=NEW.owner_id AND e.space_id=NEW.space_id
     AND e.consumer_task=NEW.consumer_task AND e.ordinal=NEW.ordinal AND e.item=NEW.item)
BEGIN SELECT RAISE(ABORT,'invalid history item'); END;

-- The immutable proof was sealed before inference. Recompute each endpoint,
-- including the decision chain, before every use. Ordinal PKs, exact count
-- and the join keep both set differences empty, even on an empty manifest.
CREATE VIEW history_certified AS
WITH live AS MATERIALIZED (SELECT * FROM history_live)
SELECT a.* FROM live a JOIN history_proof p USING(owner_id,space_id,task_id,op_ref,request_digest)
WHERE a.source_count=(SELECT count(*) FROM history_sources s WHERE s.owner_id=a.owner_id
    AND s.space_id=a.space_id AND s.consumer_task=a.task_id)
 AND a.manifest_digest=(SELECT ctsk9_sha256(json_group_array(json_array(s.ordinal,s.source_task,
    s.role,s.start_u16,s.end_u16,s.fragment_digest,s.source_epoch,s.selection) ORDER BY s.ordinal))
    FROM history_sources s WHERE s.owner_id=a.owner_id AND s.space_id=a.space_id AND s.consumer_task=a.task_id)
 AND p.proof_digest=(SELECT ctsk9_sha256(json_array('ctsk11.proof',
    json_group_array(json(i.item) ORDER BY i.ordinal)))
    FROM history_proof_items i WHERE i.owner_id=p.owner_id AND i.space_id=p.space_id AND i.consumer_task=p.task_id)
 AND a.source_count=(SELECT count(*) FROM history_sources s JOIN history_proof_items i
    USING(owner_id,space_id,consumer_task,ordinal)
    JOIN history_eligible b ON b.owner_id=s.owner_id AND b.space_id=s.space_id AND b.task_id=s.source_task
      AND b.recipient=a.recipient AND b.role=s.role AND b.source_epoch=s.source_epoch
    WHERE s.owner_id=a.owner_id AND s.space_id=a.space_id AND s.consumer_task=a.task_id
      AND i.item=json_array(s.ordinal,s.source_task,s.role,s.start_u16,s.end_u16,
        s.fragment_digest,s.source_epoch,s.selection,json(b.chain)))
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
  FROM upstream u LEFT JOIN history_authorized b ON b.owner_id=a.owner_id AND b.space_id=a.space_id
    AND b.task_id=u.task_id AND b.recipient=a.recipient);

-- Existing history_scope and history_bind both depend on this name. Keep
-- history_ready's tail predicate without re-expanding history_live twice.
CREATE VIEW history_frozen AS
SELECT a.* FROM history_certified a JOIN session_heads h USING(owner_id,space_id,session_id)
JOIN tasks b USING(owner_id,space_id,session_id,task_id)
WHERE a.draft_revision=h.generation
  AND json_extract(h.draft,'$.goal')=b.goal
  AND (a.tail_position,a.tail_version)=(SELECT coalesce(max(position),0),
      coalesce(max(version) FILTER (WHERE position=a.tail_position),0)
      FROM session_turns t WHERE t.owner_id=a.owner_id AND t.space_id=a.space_id AND t.session_id=a.session_id);

CREATE TRIGGER history_dispatch_check BEFORE UPDATE OF budget_json ON tasks
WHEN OLD.state='blocked' AND EXISTS (
  SELECT 1 FROM history_attempts a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
    AND a.task_id=NEW.task_id AND NOT EXISTS (
      SELECT 1 FROM history_frozen f WHERE f.owner_id=a.owner_id AND f.space_id=a.space_id AND f.task_id=a.task_id))
BEGIN SELECT RAISE(ABORT,'stale dispatch proof'); END;

-- At completion the session head has already advanced. Do not consult
-- history_ready here. Both publishing and future_scope=none must pass.
CREATE TRIGGER history_answer_check BEFORE UPDATE OF status ON personal_inference
WHEN NEW.status='completed' AND EXISTS (
  SELECT 1 FROM history_attempts a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
    AND a.task_id=NEW.task_id AND NOT EXISTS (
      SELECT 1 FROM history_certified f WHERE f.owner_id=a.owner_id AND f.space_id=a.space_id
        AND f.task_id=a.task_id AND (f.future_scope='none' OR EXISTS (
          SELECT 1 FROM history_turns t WHERE t.owner_id=a.owner_id AND t.space_id=a.space_id AND t.task_id=a.task_id))))
BEGIN SELECT RAISE(ABORT,'stale completion proof'); END;
