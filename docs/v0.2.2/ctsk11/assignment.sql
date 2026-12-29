-- CTSK 11. Immutable exceptions refer to exact B2 rows, never a caller's flag.

CREATE TABLE legacy_bot_trial(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, trial_id TEXT NOT NULL,
    config_digest TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,trial_id),
    FOREIGN KEY(owner_id,space_id,trial_id) REFERENCES bot_trial(owner_id,space_id,trial_id)
) STRICT;
INSERT INTO legacy_bot_trial SELECT owner_id,space_id,trial_id,config_digest FROM bot_trial;
CREATE TABLE legacy_bot_binding(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL, binding_rev INTEGER NOT NULL,
    config_digest TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,bot_id,binding_rev),
    FOREIGN KEY(owner_id,space_id,bot_id,binding_rev) REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev)
) STRICT;
INSERT INTO legacy_bot_binding SELECT owner_id,space_id,bot_id,binding_rev,config_digest FROM bot_binding_revision;
CREATE TABLE legacy_assignment(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL, run_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    request_digest TEXT NOT NULL, dependency_digest TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,task_id,run_id,assignment_id),
    FOREIGN KEY(owner_id,space_id,task_id,run_id,assignment_id) REFERENCES assignment(owner_id,space_id,task_id,run_id,assignment_id)
) STRICT;
INSERT INTO legacy_assignment SELECT owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest FROM assignment;
-- Verify in both directions inside the migration, before any new rows.
CREATE VIEW legacy_bot_mismatch AS
SELECT 'legacy_bot_trial' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,trial_id,config_digest FROM legacy_bot_trial
    EXCEPT SELECT owner_id,space_id,trial_id,config_digest FROM bot_trial)
UNION ALL
SELECT 'legacy_bot_trial' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,trial_id,config_digest FROM bot_trial
    EXCEPT SELECT owner_id,space_id,trial_id,config_digest FROM legacy_bot_trial)
UNION ALL
SELECT 'legacy_bot_binding' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,bot_id,binding_rev,config_digest FROM legacy_bot_binding
    EXCEPT SELECT owner_id,space_id,bot_id,binding_rev,config_digest FROM bot_binding_revision)
UNION ALL
SELECT 'legacy_bot_binding' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,bot_id,binding_rev,config_digest FROM bot_binding_revision
    EXCEPT SELECT owner_id,space_id,bot_id,binding_rev,config_digest FROM legacy_bot_binding)
UNION ALL
SELECT 'legacy_assignment' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest FROM legacy_assignment
    EXCEPT SELECT owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest FROM assignment)
UNION ALL
SELECT 'legacy_assignment' AS mismatch WHERE EXISTS(
    SELECT owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest FROM assignment
    EXCEPT SELECT owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest FROM legacy_assignment);
CREATE TABLE check_bot_migration(mismatch TEXT NOT NULL CHECK(0)) STRICT;
INSERT INTO check_bot_migration SELECT mismatch FROM legacy_bot_mismatch;
DROP TABLE check_bot_migration;

CREATE TRIGGER legacy_bot_trial_insert BEFORE INSERT ON legacy_bot_trial
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_bot_trial_update BEFORE UPDATE ON legacy_bot_trial
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_bot_trial_delete BEFORE DELETE ON legacy_bot_trial
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_bot_binding_insert BEFORE INSERT ON legacy_bot_binding
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_bot_binding_update BEFORE UPDATE ON legacy_bot_binding
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_bot_binding_delete BEFORE DELETE ON legacy_bot_binding
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_assignment_insert BEFORE INSERT ON legacy_assignment
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_assignment_update BEFORE UPDATE ON legacy_assignment
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;
CREATE TRIGGER legacy_assignment_delete BEFORE DELETE ON legacy_assignment
BEGIN SELECT RAISE(ABORT,'sealed B2 manifest'); END;

-- Local methods use the immutable package hash. Directory methods use the
-- digest of the complete typed grant, including the host and parent epochs.
CREATE TABLE method_scope(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('skill','directory')), object_id TEXT NOT NULL,
    method_version ANY NOT NULL CHECK(typeof(method_version)=CASE kind WHEN 'skill' THEN 'integer' ELSE 'text' END),
    digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    bot_id TEXT, decision_digest TEXT NOT NULL CHECK(length(decision_digest)=64),
    PRIMARY KEY(owner_id,space_id,kind,object_id,method_version,digest),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,bot_id) REFERENCES bot_profile(owner_id,bot_id)
) STRICT;
CREATE TRIGGER method_scope_admit BEFORE INSERT ON method_scope
WHEN NOT CASE NEW.kind
  WHEN 'skill' THEN EXISTS(SELECT 1 FROM bot_active_skill s WHERE s.owner_id=NEW.owner_id
      AND s.space_id=NEW.space_id AND s.slug=NEW.object_id AND s.version=NEW.method_version
      AND s.package_hash=NEW.digest)
  WHEN 'directory' THEN EXISTS(SELECT 1 FROM directory_eligible g WHERE g.owner_id=NEW.owner_id
      AND g.space_id=NEW.space_id AND g.grant_key=NEW.object_id AND g.digest=NEW.digest
      AND json_extract(g.ref_json,'$.version')=NEW.method_version)
  ELSE 0 END
BEGIN SELECT RAISE(ABORT,'unknown method'); END;
CREATE TRIGGER method_scope_fixed BEFORE UPDATE ON method_scope
BEGIN SELECT RAISE(ABORT,'fixed method scope'); END;
CREATE TRIGGER method_scope_keep BEFORE DELETE ON method_scope
BEGIN SELECT RAISE(ABORT,'keep method scope'); END;

-- An empty recipient disables all uses. Retain a denial even for archived
-- packages. It cannot be removed by publishing, resuming or re-enabling.
CREATE TABLE method_disable(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('skill','directory')),
    object_id TEXT NOT NULL,
    method_version ANY NOT NULL CHECK(typeof(method_version)=CASE kind WHEN 'skill' THEN 'integer' ELSE 'text' END),
    digest TEXT NOT NULL CHECK(length(digest)=64),
    recipient TEXT NOT NULL, decision_digest TEXT NOT NULL CHECK(length(decision_digest)=64),
    bot_id TEXT GENERATED ALWAYS AS (nullif(recipient,'')) STORED,
    PRIMARY KEY(owner_id,space_id,kind,object_id,method_version,digest,recipient),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,bot_id) REFERENCES bot_profile(owner_id,bot_id)
) STRICT;
CREATE TRIGGER method_disable_fixed BEFORE UPDATE ON method_disable
BEGIN SELECT RAISE(ABORT,'fixed method denial'); END;
CREATE TRIGGER method_disable_keep BEFORE DELETE ON method_disable
BEGIN SELECT RAISE(ABORT,'keep method denial'); END;
CREATE TRIGGER method_package_keep BEFORE DELETE ON skills
WHEN OLD.state IN ('active','archived')
BEGIN SELECT RAISE(ABORT,'keep published package'); END;

-- The old trial can contribute only its original integer list. Recheck the
-- exact project, role, channel, method shape and current permissions on reads.
CREATE VIEW bot_trial_order AS
SELECT t.owner_id,t.space_id,t.bot_id,t.trial_id,t.channel,
    l.trial_id IS NOT NULL AS legacy,
    CASE WHEN l.trial_id IS NULL THEN json_extract(t.config_json,'$.methods')
         ELSE json_extract(t.config_json,'$.dependencies') END AS methods,
    json_extract(t.config_json,'$.dependencies') AS integers
FROM bot_trial t LEFT JOIN legacy_bot_trial l USING(owner_id,space_id,trial_id,config_digest);

CREATE VIEW bot_trial_method AS
SELECT t.owner_id,t.space_id,t.bot_id,t.trial_id,t.legacy,
    m.key+1 AS ordinal,m.value AS spec,json_extract(m.value,'$.kind') AS kind,
    CASE json_extract(m.value,'$.kind') WHEN 'skill' THEN json_extract(m.value,'$.id')
         ELSE json_extract(m.value,'$.ref.key') END AS object_id,
    CASE json_extract(m.value,'$.kind') WHEN 'skill' THEN json_extract(m.value,'$.version')
         ELSE json_extract(m.value,'$.ref.version') END AS method_version,
    json_extract(m.value,'$.digest') AS digest
FROM bot_trial_order t JOIN json_each(t.methods) m WHERE m.type='object';

CREATE VIEW bot_method_current AS
SELECT m.* FROM bot_trial_method m
LEFT JOIN method_scope s USING(owner_id,space_id,kind,object_id,method_version,digest)
WHERE (s.bot_id IS NULL OR s.bot_id=m.bot_id) AND (s.kind IS NOT NULL OR m.legacy=1)
 AND NOT EXISTS(SELECT 1 FROM method_disable d WHERE d.owner_id=m.owner_id AND d.space_id=m.space_id
     AND d.kind=m.kind AND d.object_id=m.object_id AND d.method_version=m.method_version
     AND d.digest=m.digest AND d.recipient IN ('',m.bot_id))
 AND json_type(m.spec,'$.required')='true' AND json_type(m.spec,'$.digest')='text'
 AND (SELECT count(*) FROM json_each(m.spec))=CASE m.kind WHEN 'skill' THEN 6 ELSE 5 END
 AND CASE m.kind
    WHEN 'skill' THEN json_extract(m.spec,'$.purpose')='review' AND json_type(m.spec,'$.id')='text'
      AND json_type(m.spec,'$.version')='integer'
      AND EXISTS(SELECT 1 FROM bot_active_skill k WHERE k.owner_id=m.owner_id AND k.space_id=m.space_id
        AND k.slug=m.object_id AND k.version=json_extract(m.spec,'$.version') AND k.package_hash=m.digest)
    WHEN 'directory' THEN m.legacy=0 AND json_extract(m.spec,'$.purpose')='read'
      AND json_type(m.spec,'$.ref')='object'
      AND EXISTS(SELECT 1 FROM directory_eligible g WHERE g.owner_id=m.owner_id AND g.space_id=m.space_id
        AND g.grant_key=m.object_id AND g.epoch=json_extract(m.spec,'$.ref.epoch')
        AND g.ref_json=json_extract(m.spec,'$.ref') AND g.digest=m.digest AND g.digest=ctsk9_sha256(g.ref_json))
 END;

CREATE VIEW bot_trial_current AS
SELECT t.* FROM bot_trial t JOIN bot_trial_project p USING(owner_id,space_id,project_epoch,policy_revision)
WHERE (t.channel='local' OR p.model_enabled=1)
  AND t.draft_rev=(SELECT max(draft_rev) FROM bot_draft d
    WHERE d.owner_id=t.owner_id AND d.bot_id=t.bot_id AND d.draft_id=t.draft_id)
  AND EXISTS(SELECT 1 FROM bot_trial_order x
      WHERE x.owner_id=t.owner_id AND x.space_id=t.space_id AND x.trial_id=t.trial_id
        AND (x.legacy=0 OR json_type(t.config_json,'$.methods') IS NULL)
        AND CASE t.channel WHEN 'model' THEN x.methods='[]'
            ELSE json_array_length(x.methods) BETWEEN (1-x.legacy) AND 8 END
        AND json_array_length(x.methods)=(SELECT count(DISTINCT json_array(m.kind,m.object_id))
            FROM bot_method_current m WHERE m.owner_id=x.owner_id AND m.space_id=x.space_id
             AND m.trial_id=x.trial_id)
        AND x.integers=(SELECT json_group_array(json(m.spec) ORDER BY m.ordinal)
            FROM bot_trial_method m WHERE m.owner_id=x.owner_id AND m.space_id=x.space_id
             AND m.trial_id=x.trial_id AND m.kind='skill'));

CREATE TRIGGER bot_trial_admit BEFORE INSERT ON bot_trial
WHEN NEW.config_digest IS NOT ctsk9_sha256(NEW.config_json)
 OR json_type(NEW.config_json,'$.methods') IS NOT 'array'
 OR json_type(NEW.config_json,'$.method_count') IS NOT 'integer'
 OR json_extract(NEW.config_json,'$.method_count') IS NOT json_array_length(NEW.config_json,'$.methods')
 OR json_extract(NEW.config_json,'$.method_digest') IS NOT ctsk9_sha256(json_extract(NEW.config_json,'$.methods'))
 OR EXISTS(SELECT 1 FROM json_tree(NEW.config_json) WHERE key IS NOT NULL
           GROUP BY parent,key HAVING count(*)>1)
 OR NOT EXISTS(SELECT 1 FROM bot_draft d WHERE d.owner_id=NEW.owner_id AND d.bot_id=NEW.bot_id
       AND d.draft_id=NEW.draft_id AND d.draft_rev=NEW.draft_rev
       AND d.digest=json_extract(NEW.config_json,'$.role_digest')
       AND d.instruction_revision=json_extract(NEW.config_json,'$.instruction_revision'))
 OR json_extract(NEW.config_json,'$.route.channel') IS NOT NEW.channel
 -- The trial freezes one project route, never a session's network grant.
 -- Require exactly one of each field, not a null permit or duplicate key.
 OR (NEW.channel='model' AND (
    (SELECT count(*) FROM json_each(NEW.config_json) WHERE key='route')<>1
    OR NOT EXISTS(SELECT count(*) FROM json_each(NEW.config_json,'$.route')
        HAVING count(*)=8 AND count(DISTINCT key)=8
        AND min(CASE WHEN key='config_revision' THEN type='integer' AND value>0
                     WHEN key='account' THEN type='text' AND length(value)=64 AND value NOT GLOB '*[^0-9a-f]*'
                     WHEN key IN ('channel','meter','provider','billing','auth_method','model')
                         THEN type='text' AND length(value)>0
                     ELSE 0 END)=1)))
 OR NOT EXISTS(SELECT 1 FROM bot_operation o JOIN bot_profile p USING(owner_id,bot_id)
    WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id AND o.bot_id=NEW.bot_id
      AND o.tested=NEW.op_ref AND o.target_id=NEW.trial_id AND o.accepted_ms<NEW.expires_ms
      AND p.status='active' AND p.control_epoch=NEW.profile_epoch
      AND o.expected_revision=NEW.binding_epoch AND NEW.binding_epoch=coalesce(
          (SELECT control_epoch FROM bot_binding WHERE owner_id=NEW.owner_id
             AND space_id=NEW.space_id AND bot_id=NEW.bot_id),0))
BEGIN SELECT RAISE(ABORT,'invalid trial'); END;

-- New bindings require a fresh-format trial. Old bindings remain usable only
-- when the sealed revision points to the exact sealed trial, including recovery.
CREATE TRIGGER bot_enable BEFORE INSERT ON bot_binding_revision
WHEN NEW.binding_rev<>1+coalesce((SELECT max(binding_rev) FROM bot_binding_revision
     WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND bot_id=NEW.bot_id),0)
 OR NOT EXISTS(
    SELECT 1 FROM bot_trial_current t JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
    JOIN bot_revision v USING(owner_id,bot_id,draft_id,draft_rev)
    JOIN bot_profile p USING(owner_id,bot_id)
    JOIN bot_operation o USING(owner_id,space_id,bot_id)
    LEFT JOIN bot_binding b USING(owner_id,space_id,bot_id)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.bot_id=NEW.bot_id
      AND t.trial_id=NEW.trial_id AND t.config_digest=NEW.config_digest AND r.verdict='verified'
      AND r.actual_digest=t.config_digest
      AND NOT EXISTS(SELECT 1 FROM legacy_bot_trial l WHERE l.owner_id=t.owner_id
           AND l.space_id=t.space_id AND l.trial_id=t.trial_id)
      AND v.version=NEW.version AND p.status='active' AND p.control_epoch=t.profile_epoch
      AND o.enabled=NEW.op_ref AND o.target_id=t.bot_id AND r.checked_ms<=o.accepted_ms
      AND o.accepted_ms<t.expires_ms AND o.expected_revision=t.binding_epoch
      AND t.binding_epoch=coalesce(b.control_epoch,0) AND coalesce(b.status,'new') NOT IN ('pending','applied_unverified','paused'))
BEGIN SELECT RAISE(ABORT,'binding not verified'); END;

CREATE VIEW bot_binding_current AS
SELECT v.* FROM bot_binding_revision v
JOIN bot_trial_current t USING(owner_id,space_id,bot_id,trial_id,config_digest)
JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
LEFT JOIN legacy_bot_binding b USING(owner_id,space_id,bot_id,binding_rev,config_digest)
LEFT JOIN legacy_bot_trial l USING(owner_id,space_id,trial_id,config_digest)
WHERE r.verdict='verified' AND r.actual_digest=v.config_digest
  AND (l.trial_id IS NULL)=(b.binding_rev IS NULL);

CREATE TRIGGER bot_readback BEFORE INSERT ON bot_activation
WHEN NEW.stage>0 AND NOT EXISTS(
    SELECT 1 FROM bot_binding b JOIN bot_profile p USING(owner_id,bot_id)
    JOIN bot_activation a USING(owner_id,space_id,bot_id,change_rev)
    JOIN bot_binding_revision v ON v.owner_id=b.owner_id AND v.space_id=b.space_id AND v.bot_id=b.bot_id
      AND v.binding_rev=b.change_rev
    JOIN bot_trial t ON t.owner_id=v.owner_id AND t.space_id=v.space_id AND t.trial_id=v.trial_id
    WHERE b.owner_id=NEW.owner_id AND b.space_id=NEW.space_id AND b.bot_id=NEW.bot_id
      AND b.change_rev=NEW.change_rev AND b.control_epoch=t.binding_epoch+1
      AND b.status=a.phase AND b.binding_rev IS a.pointer
      AND a.stage=(SELECT max(last.stage) FROM bot_activation last WHERE last.owner_id=b.owner_id
          AND last.space_id=b.space_id AND last.bot_id=b.bot_id AND last.change_rev=b.change_rev)
      AND CASE NEW.stage
        WHEN 1 THEN a.stage=0 AND a.phase='pending'
        WHEN 2 THEN a.stage=1 AND a.phase='applied_unverified'
        WHEN 3 THEN a.stage IN (1,2) AND a.phase='failed'
        WHEN 4 THEN a.stage=3 AND a.phase='applied_unverified'
      END
      AND a.previous_rev IS NEW.previous_rev AND NEW.checked_ms>=a.checked_ms
      -- Recording failure may only disable. It must still work after expiry
      -- or a policy change that removes the trial from bot_trial_current.
      AND (NEW.phase='failed' OR (p.status='active' AND p.control_epoch=t.profile_epoch AND EXISTS(
          SELECT 1 FROM bot_binding_revision target
          JOIN bot_trial_current live USING(owner_id,space_id,bot_id,trial_id)
          JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
          WHERE target.owner_id=b.owner_id AND target.space_id=b.space_id AND target.bot_id=b.bot_id
            AND target.binding_rev=NEW.pointer AND live.profile_epoch=p.control_epoch
            AND live.config_digest=target.config_digest
            AND EXISTS(SELECT 1 FROM bot_trial_order x
               WHERE x.owner_id=target.owner_id AND x.space_id=target.space_id AND x.trial_id=target.trial_id
                 AND x.legacy=EXISTS(SELECT 1 FROM legacy_bot_binding l WHERE l.owner_id=target.owner_id
                   AND l.space_id=target.space_id AND l.bot_id=target.bot_id
                   AND l.binding_rev=target.binding_rev AND l.config_digest=target.config_digest))
            AND NEW.checked_ms<live.expires_ms AND r.verdict='verified'
            AND NEW.actual_digest=target.config_digest AND r.actual_digest=target.config_digest))))
BEGIN SELECT RAISE(ABORT,'stale readback'); END;

CREATE TRIGGER bot_resume_methods BEFORE INSERT ON bot_control
WHEN NEW.status='verified' AND NOT EXISTS(
    SELECT 1 FROM bot_binding b JOIN bot_binding_current v USING(owner_id,space_id,bot_id,binding_rev)
    WHERE b.owner_id=NEW.owner_id AND b.space_id=NEW.space_id AND b.bot_id=NEW.bot_id)
BEGIN SELECT RAISE(ABORT,'stale binding methods'); END;

-- This reverse FK forbids committed partial orders. Empty is reserved for
-- model assignments, which may never carry local methods or directory text.
CREATE TABLE assignment_order(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    run_id TEXT NOT NULL, assignment_id TEXT NOT NULL, method_count INTEGER NOT NULL CHECK(method_count BETWEEN 0 AND 8),
    method_digest TEXT NOT NULL CHECK(length(method_digest)=64),
    PRIMARY KEY(owner_id,space_id,task_id,run_id,assignment_id),
    UNIQUE(owner_id,space_id,assignment_id),
    FOREIGN KEY(owner_id,space_id,task_id,run_id,assignment_id)
        REFERENCES assignment(owner_id,space_id,task_id,run_id,assignment_id) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE TRIGGER assignment_order_admit BEFORE INSERT ON assignment_order
WHEN EXISTS(SELECT 1 FROM assignment a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
      AND a.assignment_id=NEW.assignment_id)
BEGIN SELECT RAISE(ABORT,'closed assignment'); END;
CREATE TRIGGER assignment_order_fixed BEFORE UPDATE ON assignment_order
BEGIN SELECT RAISE(ABORT,'fixed assignment order'); END;
CREATE TRIGGER assignment_order_keep BEFORE DELETE ON assignment_order
BEGIN SELECT RAISE(ABORT,'keep assignment order'); END;

CREATE TABLE assignment_method(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 8),
    spec TEXT NOT NULL CHECK(json_valid(spec) AND json_type(spec)='object'),
    kind TEXT GENERATED ALWAYS AS (json_extract(spec,'$.kind')) STORED NOT NULL CHECK(kind IN ('skill','directory')),
    object_id TEXT GENERATED ALWAYS AS (CASE kind WHEN 'skill' THEN json_extract(spec,'$.id')
        ELSE json_extract(spec,'$.ref.key') END) STORED NOT NULL,
    method_version ANY GENERATED ALWAYS AS (CASE kind WHEN 'skill' THEN json_extract(spec,'$.version')
        ELSE json_extract(spec,'$.ref.version') END) STORED NOT NULL,
    digest TEXT GENERATED ALWAYS AS (json_extract(spec,'$.digest')) STORED NOT NULL,
    PRIMARY KEY(owner_id,space_id,assignment_id,ordinal),
    UNIQUE(owner_id,space_id,assignment_id,kind,object_id),
    FOREIGN KEY(owner_id,space_id,assignment_id) REFERENCES assignment_order(owner_id,space_id,assignment_id)
) STRICT;
CREATE INDEX method_consumers ON assignment_method(owner_id,space_id,kind,object_id,method_version,digest);
CREATE TRIGGER assignment_method_admit BEFORE INSERT ON assignment_method
WHEN EXISTS(SELECT 1 FROM assignment a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
      AND a.assignment_id=NEW.assignment_id)
 OR NOT EXISTS(SELECT 1 FROM assignment_order h WHERE h.owner_id=NEW.owner_id AND h.space_id=NEW.space_id
      AND h.assignment_id=NEW.assignment_id AND NEW.ordinal<=h.method_count AND NEW.spec=json(NEW.spec))
BEGIN SELECT RAISE(ABORT,'closed or invalid method order'); END;
CREATE TRIGGER assignment_method_fixed BEFORE UPDATE ON assignment_method
BEGIN SELECT RAISE(ABORT,'fixed assignment method'); END;
CREATE TRIGGER assignment_method_keep BEFORE DELETE ON assignment_method
BEGIN SELECT RAISE(ABORT,'keep assignment method'); END;

CREATE VIEW assignment_complete_order AS
SELECT h.*,(SELECT json_group_array(json(m.spec) ORDER BY m.ordinal) FROM assignment_method m
         WHERE m.owner_id=h.owner_id AND m.space_id=h.space_id AND m.assignment_id=h.assignment_id) AS methods
FROM assignment_order h WHERE h.method_count=(SELECT count(*) FROM assignment_method m
      WHERE m.owner_id=h.owner_id AND m.space_id=h.space_id AND m.assignment_id=h.assignment_id);

-- The request commits the complete assignment fields and the configuration
-- that was actually verified. Order is hashed as compact JSON, exactly once.
CREATE TRIGGER assignment_admit BEFORE INSERT ON assignment
WHEN NEW.dependency_digest IS NOT ctsk9_sha256(NEW.dependencies)
 OR NOT EXISTS(
    SELECT 1 FROM bot_operation o JOIN bot_binding b USING(owner_id,space_id,bot_id)
    JOIN bot_profile f USING(owner_id,bot_id)
    JOIN bot_binding_current v USING(owner_id,space_id,bot_id,binding_rev)
    JOIN bot_trial tr USING(owner_id,space_id,bot_id,trial_id)
    JOIN bot_trial_order x USING(owner_id,space_id,bot_id,trial_id)
    JOIN assignment_complete_order h USING(owner_id,space_id)
    JOIN bot_trial_project cp ON cp.owner_id=tr.owner_id AND cp.space_id=tr.space_id
      AND cp.project_epoch=tr.project_epoch AND cp.policy_revision=tr.policy_revision
      AND (tr.channel='local' OR cp.model_enabled=1)
    JOIN submission_gates sg USING(owner_id,space_id)
    JOIN tasks t USING(owner_id,space_id,task_id)
    JOIN visible_sessions session USING(owner_id,space_id,session_id)
    WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id AND o.op_ref=NEW.op_ref
      AND o.action='assignment.request' AND o.target_id=NEW.intent_id AND o.request_digest=NEW.request_digest
      AND v.version=NEW.version AND h.task_id=NEW.task_id AND h.run_id=NEW.run_id
      AND h.assignment_id=NEW.assignment_id AND h.methods=x.methods
      AND (NEW.kind='bot_model' OR h.method_count>0) AND h.method_digest=ctsk9_sha256(h.methods)
      AND NEW.request_digest=ctsk9_sha256(json_array('assignment.v11',NEW.owner_id,NEW.space_id,
          NEW.task_id,NEW.session_id,NEW.run_id,NEW.assignment_id,NEW.kind,NEW.bot_id,NEW.version,
          NEW.binding_rev,NEW.grant_epoch,NEW.profile_epoch,NEW.binding_epoch,NEW.project_epoch,
          NEW.intent_id,NEW.input_digest,NEW.acceptance_digest,NEW.evidence_digest,NEW.max_attempts,
          NEW.route,NEW.dependency_digest,v.config_digest,h.method_count,h.method_digest))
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
      AND sg.enabled=1 AND sg.generation=NEW.project_epoch AND session.archived=0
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

-- No path from this predicate back through dispatch_open. Legacy admission
-- requires *all three* sealed rows and the exact integer projection.
CREATE VIEW assignment_method_current AS
SELECT a.owner_id,a.space_id,a.task_id,a.run_id,a.assignment_id
FROM assignment a JOIN bot_binding_current v USING(owner_id,space_id,bot_id,binding_rev,version)
JOIN bot_trial_order x USING(owner_id,space_id,bot_id,trial_id)
LEFT JOIN legacy_assignment l USING(owner_id,space_id,task_id,run_id,assignment_id,request_digest,dependency_digest)
LEFT JOIN assignment_complete_order h USING(owner_id,space_id,task_id,run_id,assignment_id)
WHERE a.dependencies=x.integers AND a.dependency_digest=ctsk9_sha256(a.dependencies)
  AND a.dependencies=(SELECT json_group_array(json(d.spec) ORDER BY d.ordinal) FROM assignment_dependency d
      WHERE d.owner_id=a.owner_id AND d.space_id=a.space_id AND d.assignment_id=a.assignment_id)
  AND ((h.assignment_id IS NOT NULL AND h.methods=x.methods AND h.method_digest=ctsk9_sha256(h.methods)
          AND (a.kind='bot_model' OR h.method_count>0))
       OR (l.assignment_id IS NOT NULL AND x.legacy=1 AND x.methods=a.dependencies));

CREATE VIEW bot_dispatch_eligible AS
SELECT a.owner_id,a.space_id,a.task_id,a.run_id,a.kind
FROM assignment a JOIN assignment_method_current m USING(owner_id,space_id,task_id,run_id,assignment_id)
JOIN bot_profile f USING(owner_id,bot_id)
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

-- B2 guarded UPDATE OF state only. Prevent injecting a running unit, moving
-- one across runs or changing the terminal receipt underneath an attribution.
CREATE TRIGGER bot_unit_insert BEFORE INSERT ON task_units
WHEN NEW.state<>'queued' AND EXISTS(SELECT 1 FROM task_runs r JOIN assignment_origin o
     USING(owner_id,space_id,task_id) WHERE r.execution_id=NEW.execution_id)
BEGIN SELECT RAISE(ABORT,'member unit must queue'); END;
CREATE TRIGGER bot_unit_identity BEFORE UPDATE ON task_units
WHEN (NEW.execution_id<>OLD.execution_id OR NEW.ordinal<>OLD.ordinal OR OLD.state='completed'
      OR (NEW.state='completed' AND OLD.state<>'running'))
  AND EXISTS(SELECT 1 FROM task_runs r JOIN assignment_origin o USING(owner_id,space_id,task_id)
      WHERE r.execution_id IN (OLD.execution_id,NEW.execution_id))
BEGIN SELECT RAISE(ABORT,'fixed member unit'); END;
CREATE TRIGGER bot_unit_keep BEFORE DELETE ON task_units
WHEN EXISTS(SELECT 1 FROM task_runs r JOIN assignment_origin o USING(owner_id,space_id,task_id)
      WHERE r.execution_id=OLD.execution_id)
BEGIN SELECT RAISE(ABORT,'keep member unit'); END;

-- Only an actual metered checklist call and its completed unit can supply
-- evidence. Each position records the checked or viewed reference. An adopt
-- receipt records the user's choice, independently of the later acceptance.
CREATE TABLE method_use(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, use_id TEXT NOT NULL CHECK(length(use_id)=32),
    task_id TEXT NOT NULL, run_id TEXT NOT NULL, assignment_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL, unit_no INTEGER NOT NULL, attempt_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('view','adopt','check')),
    receipt_digest TEXT NOT NULL CHECK(length(receipt_digest)=64),
    PRIMARY KEY(owner_id,space_id,use_id),
    UNIQUE(owner_id,space_id,assignment_id,unit_no,ordinal),
    FOREIGN KEY(owner_id,space_id,task_id,run_id,assignment_id)
       REFERENCES assignment(owner_id,space_id,task_id,run_id,assignment_id),
    FOREIGN KEY(owner_id,space_id,assignment_id,ordinal)
       REFERENCES assignment_method(owner_id,space_id,assignment_id,ordinal),
    FOREIGN KEY(owner_id,space_id,assignment_id,attempt_id)
       REFERENCES assignment_attempt(owner_id,space_id,assignment_id,attempt_id),
    FOREIGN KEY(run_id,unit_no) REFERENCES task_units(execution_id,ordinal)
) STRICT;
CREATE TRIGGER method_use_admit BEFORE INSERT ON method_use
WHEN NOT EXISTS(
    SELECT 1 FROM assignment a JOIN assignment_attempt x USING(owner_id,space_id,assignment_id)
    JOIN assignment_order h USING(owner_id,space_id,task_id,run_id,assignment_id)
    JOIN assignment_method m USING(owner_id,space_id,assignment_id)
    JOIN tool_journal j ON j.owner_id=a.owner_id AND j.space_id=a.space_id AND j.task_id=a.task_id
        AND j.execution_id=x.execution_key AND j.request_hash=x.request_hash AND j.session_id=a.session_id
    JOIN task_units u USING(execution_id)
    JOIN json_each(j.result_json,'$.methods') r ON r.key=m.ordinal-1
    WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.assignment_id=NEW.assignment_id
      AND a.task_id=NEW.task_id AND a.run_id=NEW.run_id AND a.kind='local'
      AND x.call_kind='tool' AND x.execution_key=a.run_id AND x.attempt_id=NEW.attempt_id
      AND j.tool_name='checklist' AND j.tool_version='project_local_v3' AND j.state='completed'
      AND u.state='completed' AND u.unit='checklist' AND u.mode='work' AND u.ordinal=NEW.unit_no
      AND u.output_hash=j.result_hash AND u.evidence IS NOT NULL AND j.result_hash=ctsk9_sha256(j.result_json)
      AND h.method_count=json_array_length(j.result_json,'$.methods') AND m.ordinal=NEW.ordinal
      AND (m.kind='skill')=(NEW.action='check') AND json_extract(r.value,'$.action')=NEW.action
      AND json_extract(r.value,'$.digest')=m.digest AND json_extract(r.value,'$.ordinal')=m.ordinal
      AND NEW.receipt_digest=ctsk9_sha256(json_array(a.task_id,a.run_id,x.attempt_id,u.ordinal,
           u.output_hash,u.evidence,h.method_digest,m.ordinal,r.value||'')))
BEGIN SELECT RAISE(ABORT,'missing verified method receipt'); END;
CREATE TRIGGER method_use_fixed BEFORE UPDATE ON method_use
BEGIN SELECT RAISE(ABORT,'fixed method receipt'); END;
CREATE TRIGGER method_use_keep BEFORE DELETE ON method_use
BEGIN SELECT RAISE(ABORT,'keep method receipt'); END;
CREATE VIEW method_use_eligible AS
SELECT u.* FROM method_use u JOIN assignment_method_current a USING(owner_id,space_id,task_id,run_id,assignment_id)
WHERE u.action IN ('adopt','check');
