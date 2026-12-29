-- CTSK-side negative authority. Only the independent DIR3 reader can attest
-- content and physical identity. Each reservation is itself a durable fence.
CREATE TABLE directory_order(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    epoch INTEGER NOT NULL CHECK(epoch>0),
    scope TEXT NOT NULL CHECK(length(scope)=64),
    instance TEXT NOT NULL CHECK(length(instance)=64),
    identity TEXT NOT NULL CHECK(length(identity)>0),
    operation TEXT NOT NULL CHECK(length(operation)=32 AND operation NOT GLOB '*[^0-9a-f]*'),
    seq INTEGER NOT NULL CHECK(seq>0),
    previous TEXT NOT NULL CHECK(length(previous)=64),
    result TEXT NOT NULL CHECK(length(result)=64),
    action TEXT NOT NULL CHECK(action IN ('enable','disable','suspend','remove','off','quarantine')),
    prior TEXT CHECK(prior IS NULL OR length(prior)=64),
    cuts TEXT NOT NULL CHECK(json_valid(cuts) AND json_type(cuts)='array'),
    ref_json TEXT CHECK(ref_json IS NULL OR (json_valid(ref_json) AND json_type(ref_json)='object')),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
    PRIMARY KEY(owner_id,space_id,epoch),
    UNIQUE(owner_id,space_id,operation),
    UNIQUE(owner_id,space_id,epoch,operation,request_digest,result),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    CHECK((action='enable')=(ref_json IS NOT NULL)),
    CHECK(action='enable' OR ((action IN ('off','quarantine'))=(prior IS NULL)))
) STRICT;
CREATE TABLE directory_ack(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, epoch INTEGER NOT NULL,
    operation TEXT NOT NULL, request_digest TEXT NOT NULL, result TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('applied','aborted','quarantined')),
    fence_epoch INTEGER NOT NULL CHECK(fence_epoch>=epoch),
    observed_seq INTEGER NOT NULL CHECK(observed_seq>=0),
    observed_result TEXT NOT NULL CHECK(length(observed_result)=64),
    PRIMARY KEY(owner_id,space_id,epoch),
    FOREIGN KEY(owner_id,space_id,epoch,operation,request_digest,result)
        REFERENCES directory_order(owner_id,space_id,epoch,operation,request_digest,result),
    -- If tightened while pending, both original and quarantine must settle together.
    FOREIGN KEY(owner_id,space_id,fence_epoch) REFERENCES directory_ack(owner_id,space_id,epoch)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE VIEW directory_pending AS
SELECT d.* FROM directory_order d LEFT JOIN directory_ack a USING(owner_id,space_id,epoch)
WHERE a.epoch IS NULL;
-- Epoch counts reservations. The DIR sequence counts only confirmed physical writes.
CREATE VIEW directory_anchor AS
SELECT d.owner_id,d.space_id,coalesce(a.epoch,0) AS epoch,
       coalesce(a.observed_seq,0) AS seq,coalesce(a.observed_result,d.previous) AS result
FROM directory_order d LEFT JOIN directory_ack a
  ON a.owner_id=d.owner_id AND a.space_id=d.space_id AND a.epoch=(
      SELECT max(c.epoch) FROM directory_ack c WHERE c.owner_id=d.owner_id AND c.space_id=d.space_id
       AND c.state='applied')
WHERE d.epoch=1;

CREATE TRIGGER directory_ack_cas BEFORE INSERT ON directory_ack
WHEN NEW.fence_epoch IS NOT (SELECT max(epoch) FROM directory_order
       WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id)
 OR NEW.epoch IS NOT (SELECT min(epoch) FROM directory_pending
       WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id)
 OR NOT EXISTS(SELECT 1 FROM directory_order d JOIN directory_anchor h USING(owner_id,space_id)
    WHERE d.owner_id=NEW.owner_id AND d.space_id=NEW.space_id AND d.epoch=NEW.epoch
    AND d.operation=NEW.operation AND d.request_digest=NEW.request_digest AND d.result=NEW.result
    AND (d.epoch=NEW.fence_epoch OR EXISTS(
         SELECT 1 FROM directory_pending q WHERE q.owner_id=d.owner_id AND q.space_id=d.space_id
            AND q.epoch=NEW.fence_epoch AND q.action='quarantine'))
    AND CASE NEW.state
      WHEN 'applied' THEN d.action<>'quarantine' AND d.seq=h.seq+1 AND d.previous=h.result
         AND NEW.observed_seq=d.seq AND NEW.observed_result=d.result
      WHEN 'aborted' THEN d.action<>'quarantine' AND d.seq=h.seq+1 AND d.previous=h.result
         AND NEW.observed_seq=h.seq AND NEW.observed_result=h.result
      WHEN 'quarantined' THEN d.action='quarantine' AND d.epoch=NEW.fence_epoch
         AND NEW.observed_seq=h.seq AND NEW.observed_result=h.result
    END)
BEGIN SELECT RAISE(ABORT,'stale directory readback'); END;
CREATE TRIGGER directory_order_keep BEFORE DELETE ON directory_order
BEGIN SELECT RAISE(ABORT,'retain reservation'); END;
CREATE TRIGGER directory_order_fixed BEFORE UPDATE ON directory_order
BEGIN SELECT RAISE(ABORT,'fixed reservation'); END;
CREATE TRIGGER directory_ack_keep BEFORE DELETE ON directory_ack
BEGIN SELECT RAISE(ABORT,'retain readback'); END;
CREATE TRIGGER directory_ack_fixed BEFORE UPDATE ON directory_ack
BEGIN SELECT RAISE(ABORT,'fixed readback'); END;

-- The physical slot still exists after a failed change or suspension. Use this
-- inventory ONLY for replacement CAS and closure, never for an access check.
CREATE VIEW directory_owned AS
SELECT d.owner_id,d.space_id,d.epoch,d.ref_json,
    d.ref_json->>'$.key' AS grant_key,d.ref_json->>'$.slot' AS slot,
    d.ref_json->>'$.parent' AS parent,d.ref_json->>'$.source' AS source,
    d.ref_json->>'$.kind' AS kind,d.ref_json->>'$.access' AS access
 FROM directory_order d JOIN directory_ack a USING(owner_id,space_id,epoch)
 WHERE a.state='applied' AND d.action='enable' AND NOT EXISTS(
    SELECT 1 FROM directory_order n JOIN directory_ack b USING(owner_id,space_id,epoch)
     WHERE n.owner_id=d.owner_id AND n.space_id=d.space_id AND n.epoch>d.epoch
      AND b.state='applied' AND n.action IN ('enable','disable','remove')
      AND EXISTS(SELECT 1 FROM json_each(n.cuts) c WHERE c.value=d.ref_json->>'$.key'));
CREATE VIEW directory_live AS
SELECT p.* FROM directory_owned p WHERE NOT EXISTS(
    SELECT 1 FROM directory_order n WHERE n.owner_id=p.owner_id AND n.space_id=p.space_id
     AND n.epoch>p.epoch AND (n.action IN ('off','quarantine') OR EXISTS(
       SELECT 1 FROM json_each(n.cuts) c WHERE c.value=p.grant_key)));
CREATE VIEW directory_eligible AS
SELECT d.owner_id,d.space_id,d.grant_key,d.epoch,d.ref_json,ctsk9_sha256(d.ref_json) AS digest
 FROM directory_live d JOIN local_spaces s USING(owner_id,space_id)
 JOIN submission_gates g USING(owner_id,space_id)
 WHERE d.kind='skills' AND d.access='read' AND g.enabled=1 AND (d.parent IS NULL OR EXISTS(
    SELECT 1 FROM directory_live p WHERE p.owner_id=d.owner_id AND p.space_id=d.space_id
      AND p.grant_key=d.parent AND p.kind='plugins' AND p.source=d.source
      AND p.epoch=d.ref_json->>'$.parent_epoch' AND p.access='read'
      AND p.ref_json->>'$.version'=d.ref_json->>'$.parent_version'
      AND p.ref_json->>'$.revision'=d.ref_json->>'$.parent_revision'));

CREATE TRIGGER directory_reserve BEFORE INSERT ON directory_order
WHEN NEW.owner_id IS NOT (SELECT owner_id FROM personal_home)
 OR NEW.epoch<>(SELECT coalesce(max(epoch),0)+1 FROM directory_order
                 WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id)
 OR (NEW.epoch=1 AND NEW.seq<>1)
 OR EXISTS(SELECT 1 FROM directory_order d WHERE d.epoch=1 AND
       (d.instance<>NEW.instance OR d.identity<>NEW.identity
        OR (d.scope=NEW.scope AND (d.owner_id<>NEW.owner_id OR d.space_id<>NEW.space_id))))
 OR (NEW.epoch>1 AND NOT EXISTS(
     SELECT 1 FROM directory_order d JOIN directory_anchor h USING(owner_id,space_id)
     WHERE d.owner_id=NEW.owner_id AND d.space_id=NEW.space_id AND d.epoch=NEW.epoch-1
       AND d.instance=NEW.instance AND d.identity=NEW.identity AND d.scope=NEW.scope
       AND NEW.seq=h.seq+1 AND NEW.previous=h.result))
 OR (NEW.action='quarantine' AND NEW.previous<>NEW.result)
 OR EXISTS(SELECT 1 FROM directory_pending p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
           AND (NEW.action<>'quarantine' OR p.action='quarantine'))
 OR NEW.request_digest IS NOT ctsk9_sha256(json_array(NEW.owner_id,NEW.space_id,NEW.epoch,NEW.scope,
       NEW.instance,NEW.identity,NEW.operation,NEW.seq,NEW.previous,NEW.result,NEW.action,NEW.prior,NEW.cuts,NEW.ref_json))
 OR (NEW.action='enable' AND (
     NEW.prior IS NOT (SELECT grant_key FROM directory_owned p WHERE p.owner_id=NEW.owner_id
        AND p.space_id=NEW.space_id AND p.slot=NEW.ref_json->>'$.slot')
     OR EXISTS(SELECT 1 FROM directory_owned p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
        AND p.grant_key=NEW.ref_json->>'$.key' AND p.slot<>NEW.ref_json->>'$.slot')))
 -- Recompute the full closure from prior acknowledgments, never the window's selection.
 OR NEW.cuts IS NOT (SELECT json_group_array(grant_key) FROM (
     SELECT grant_key FROM directory_owned p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
       AND (NEW.action IN ('off','quarantine') OR CASE WHEN NEW.action='remove'
            THEN p.source=NEW.prior ELSE p.grant_key=NEW.prior OR p.parent=NEW.prior END)
     ORDER BY grant_key))
BEGIN SELECT RAISE(ABORT,'directory reservation mismatch'); END;

CREATE TRIGGER directory_reference BEFORE INSERT ON directory_order
WHEN NEW.ref_json IS NOT NULL AND NOT coalesce(
    (SELECT count(*)=21 AND count(DISTINCT key)=21 FROM json_each(NEW.ref_json))
    AND NEW.ref_json->>'$.scope'=NEW.scope
    AND NEW.ref_json->>'$.instance'=NEW.instance AND NEW.ref_json->>'$.epoch'=NEW.epoch
    AND json_type(NEW.ref_json,'$.epoch')='integer'
    AND NEW.ref_json->>'$.key'=ctsk9_sha256(json_array(NEW.ref_json->>'$.source',NEW.ref_json->>'$.slot',
                                                     NEW.ref_json->>'$.parent',NEW.ref_json->>'$.version'))
    AND NEW.ref_json->>'$.kind' IN ('skills','plugins','tools')
    AND NEW.ref_json->>'$.access' IN ('read','index')
    AND NEW.ref_json->>'$.purpose'='local_method'
    AND json_type(NEW.ref_json,'$.version')='text' AND length(NEW.ref_json->>'$.version') BETWEEN 1 AND 64
    AND (SELECT count(*)=6 FROM json_each(NEW.ref_json)
         WHERE key IN ('source','root','slot','key','digest','seal')
          AND type='text' AND length(value)=64 AND value NOT GLOB '*[^0-9a-f]*')
    AND (SELECT count(*)=4 FROM json_each(NEW.ref_json)
         WHERE key IN ('discovery','revision','generation','root_revision') AND type='integer' AND value>0)
    AND ((SELECT count(*)=4 FROM json_each(NEW.ref_json)
           WHERE key IN ('parent','parent_epoch','parent_version','parent_revision') AND type='null')
      OR (NEW.ref_json->>'$.kind'<>'plugins' AND EXISTS(
        SELECT 1 FROM directory_live p WHERE p.owner_id=NEW.owner_id AND p.space_id=NEW.space_id
         AND p.grant_key=NEW.ref_json->>'$.parent' AND p.kind='plugins'
         AND json_type(NEW.ref_json,'$.parent_epoch')='integer'
         AND json_type(NEW.ref_json,'$.parent_revision')='integer'
         AND p.source=NEW.ref_json->>'$.source' AND p.ref_json->>'$.root'=NEW.ref_json->>'$.root'
         AND p.ref_json->>'$.root_revision'=NEW.ref_json->>'$.root_revision'
         AND p.ref_json->>'$.generation'=NEW.ref_json->>'$.generation'
         AND p.ref_json->>'$.discovery'=NEW.ref_json->>'$.discovery'
         AND p.ref_json->>'$.version'=NEW.ref_json->>'$.parent_version'
         AND p.ref_json->>'$.revision'=NEW.ref_json->>'$.parent_revision'
         AND p.epoch=NEW.ref_json->>'$.parent_epoch' AND p.access='read'))),0)
BEGIN SELECT RAISE(ABORT,'invalid directory reference'); END;
