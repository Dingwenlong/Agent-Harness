-- Immutable migration watermark. Never infer trust from an old event.
CREATE VIEW review_stream AS
SELECT f.owner_id,f.space_id,t.session_id,f.rowid AS seq,f.event_id,f.task_id,
       coalesce(json_extract(t.budget_json,'$.team.root'),t.root_task_id) AS root_id,
       f.event_type,json_extract(f.payload_json,'$.outcome') AS outcome
FROM feedback_events f JOIN tasks t USING(owner_id,space_id,task_id)
WHERE f.event_type IN ('task.review','memory.review') AND t.space_id=t.root_space_id
  AND t.session_id IS NOT NULL AND f.privacy_mode='local_only';
CREATE VIEW review_modes AS
SELECT owner_id,space_id,json_extract(payload_json,'$.sid') AS session_id,
       rowid AS seq,event_id,json_extract(payload_json,'$.mode') AS mode
FROM feedback_events WHERE event_type='memory.mode' AND privacy_mode='local_only';
CREATE VIEW review_switch AS
SELECT m.* FROM review_modes m WHERE mode IS NOT coalesce(
    (SELECT p.mode FROM review_modes p WHERE p.owner_id=m.owner_id AND p.space_id=m.space_id
     AND p.session_id=m.session_id AND p.seq<m.seq ORDER BY seq DESC LIMIT 1),'hybrid');
CREATE VIEW review_stream_head AS
SELECT s.owner_id,s.space_id,s.session_id,
    coalesce((SELECT max(seq) FROM review_stream r WHERE r.owner_id=s.owner_id AND r.space_id=s.space_id
      AND r.session_id=s.session_id),0) AS seq,
    coalesce((SELECT mode FROM review_modes m WHERE m.owner_id=s.owner_id AND m.space_id=s.space_id
      AND m.session_id=s.session_id ORDER BY seq DESC LIMIT 1),'hybrid') AS mode
FROM sessions s;
CREATE TABLE review_baseline(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    seq INTEGER NOT NULL, event_id TEXT, mode TEXT NOT NULL CHECK(mode IN ('hybrid','deep_dialectic')),
    PRIMARY KEY(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,event_id) REFERENCES feedback_events(owner_id,space_id,event_id)
) STRICT;
INSERT INTO review_baseline SELECT h.owner_id,h.space_id,h.session_id,h.seq,r.event_id,h.mode
FROM review_stream_head h LEFT JOIN review_stream r USING(owner_id,space_id,session_id,seq);
CREATE TABLE review_legacy_root(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL, root_id TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,session_id,root_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES review_baseline(owner_id,space_id,session_id)
) STRICT;
INSERT INTO review_legacy_root SELECT DISTINCT owner_id,space_id,session_id,root_id FROM review_stream;
CREATE TRIGGER review_baseline_seal BEFORE INSERT ON review_baseline
BEGIN SELECT RAISE(ABORT,'sealed review baseline'); END;
CREATE TRIGGER review_roots_seal BEFORE INSERT ON review_legacy_root
BEGIN SELECT RAISE(ABORT,'sealed review roots'); END;

-- Admit a first observation only after the original transaction has established
-- its outcome. Retracted samples disappear immediately, but keep the unique key.
CREATE VIEW review_live AS
SELECT r.*, t.acceptance_revision,t.evaluation_revision,
       json_extract(t.evaluation_json,'$.evidence_digest') AS evidence_digest
FROM review_stream r JOIN tasks t USING(owner_id,space_id,session_id,task_id)
JOIN feedback_events f USING(owner_id,space_id,event_id,task_id)
JOIN visible_sessions h USING(owner_id,space_id,session_id)
WHERE h.archived=0 AND t.state='completed' AND t.outcome IN ('accepted','rejected')
  AND r.outcome=t.outcome AND t.evaluation_revision>0 AND t.parent_task_id IS NULL
  AND t.root_task_id=t.task_id AND json_type(t.budget_json,'$.team') IS NULL
  AND r.event_type='task.review' AND f.scope_json=t.scope_json AND t.privacy_mode='local_only'
  AND json_extract(t.evaluation_json,'$.task_id')=t.task_id
  AND json_extract(t.evaluation_json,'$.outcome')=t.outcome
  AND json_extract(t.evaluation_json,'$.evaluation_revision')=t.evaluation_revision
  AND json_extract(f.payload_json,'$.review_id')=r.event_id
  AND json_extract(f.payload_json,'$.acceptance_revision')=t.acceptance_revision
  AND json_extract(f.payload_json,'$.evidence_digest')=json_extract(t.evaluation_json,'$.evidence_digest')
  AND NOT EXISTS(SELECT 1 FROM feedback_events x WHERE x.owner_id=r.owner_id AND x.space_id=r.space_id
     AND x.task_id=r.task_id AND x.event_type='task.review.retract'
     AND json_extract(x.payload_json,'$.retracts_event_id')=r.event_id);
CREATE TABLE review_seen(
    id INTEGER PRIMARY KEY,
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    root_id TEXT NOT NULL, event_id TEXT NOT NULL,
    UNIQUE(owner_id,space_id,session_id,root_id),
    UNIQUE(owner_id,space_id,session_id,id),
    FOREIGN KEY(owner_id,space_id,event_id) REFERENCES feedback_events(owner_id,space_id,event_id)
) STRICT;
CREATE TRIGGER review_seen_admit BEFORE INSERT ON review_seen
WHEN EXISTS(SELECT 1 FROM review_legacy_root WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
    AND session_id=NEW.session_id AND root_id=NEW.root_id)
 OR NOT EXISTS(SELECT 1 FROM review_live WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
    AND session_id=NEW.session_id AND root_id=NEW.root_id AND event_id=NEW.event_id)
BEGIN SELECT RAISE(ABORT,'old or ineligible review'); END;
CREATE TRIGGER review_seen_order AFTER INSERT ON review_seen
WHEN NEW.id<=0 OR NEW.id<>(SELECT max(id) FROM review_seen)
BEGIN SELECT RAISE(ABORT,'non-monotone review'); END;
CREATE TABLE review_pair(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    first_id INTEGER NOT NULL, second_id INTEGER NOT NULL CHECK(second_id>first_id),
    PRIMARY KEY(owner_id,space_id,session_id,second_id),
    FOREIGN KEY(owner_id,space_id,session_id,first_id) REFERENCES review_seen(owner_id,space_id,session_id,id),
    FOREIGN KEY(owner_id,space_id,session_id,second_id) REFERENCES review_seen(owner_id,space_id,session_id,id)
) STRICT;
CREATE VIEW review_pending AS
SELECT a.* FROM review_seen a JOIN review_live r USING(owner_id,space_id,session_id,root_id,event_id)
JOIN review_switch m USING(owner_id,space_id,session_id)
WHERE m.mode='deep_dialectic' AND m.seq<r.seq AND m.seq=(
    SELECT max(seq) FROM review_switch s WHERE s.owner_id=a.owner_id AND s.space_id=a.space_id
    AND s.session_id=a.session_id)
AND NOT EXISTS(SELECT 1 FROM review_pair p WHERE p.owner_id=a.owner_id AND p.space_id=a.space_id
    AND p.session_id=a.session_id AND a.id IN (p.first_id,p.second_id));
CREATE TRIGGER review_pair_admit BEFORE INSERT ON review_pair
WHEN (SELECT count(*) FROM review_pending WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
  AND session_id=NEW.session_id AND id IN (NEW.first_id,NEW.second_id))<>2
BEGIN SELECT RAISE(ABORT,'not an independent pair'); END;
CREATE TRIGGER review_consume AFTER INSERT ON review_seen BEGIN
    INSERT INTO review_pair SELECT owner_id,space_id,session_id,min(id),max(id)
    FROM review_pending WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND session_id=NEW.session_id
    GROUP BY owner_id,space_id,session_id HAVING count(*)=2;
END;

-- A decision is its own durable result. No enrollment, budget, scheduler,
-- approval or tool can be created from a draft. Workspace uses personal_home.
CREATE TABLE learning_decision(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, domain TEXT NOT NULL
        CHECK(domain IN ('personal','project','bot','session')),
    session_id TEXT, bot_id TEXT, binding_rev INTEGER, version INTEGER,
    registration TEXT NOT NULL CHECK(length(registration)=64),
    op_key TEXT NOT NULL CHECK(length(op_key)=32 AND op_key NOT GLOB '*[^0-9a-f]*'),
    action TEXT NOT NULL CHECK(action IN ('learning.propose','learning.withdraw','memory.correct','memory.revoke')),
    kind TEXT NOT NULL CHECK(kind IN ('method','attribution','role','new_member','routine','memory')),
    target TEXT NOT NULL CHECK(length(target)=64),
    revision INTEGER NOT NULL CHECK(revision>0), expected INTEGER NOT NULL CHECK(expected=revision-1),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
    decision_digest TEXT NOT NULL CHECK(length(decision_digest)=64),
    result_digest TEXT NOT NULL CHECK(length(result_digest)=64),
    accepted_ms INTEGER NOT NULL CHECK(accepted_ms>0),
    memory_id TEXT, memory_rev INTEGER,
    -- An opaque content reference, never runnable settings.
    draft_json TEXT NOT NULL CHECK(json_valid(draft_json) AND json_type(draft_json)='object'),
    suppression_key TEXT, policy_revision INTEGER NOT NULL CHECK(policy_revision>0),
    -- An attribution proposal cannot advance a decision chain without
    -- the matching verified contribution. A withdrawal appends no new credit.
    credit_target TEXT GENERATED ALWAYS AS
        (CASE WHEN kind='attribution' AND action='learning.propose' THEN target END) STORED,
    PRIMARY KEY(owner_id,space_id,registration,action,op_key),
    UNIQUE(owner_id,space_id,target,revision),
    FOREIGN KEY(owner_id,space_id,credit_target,revision)
        REFERENCES learning_credit(owner_id,space_id,target,revision) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,bot_id,binding_rev,version)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev,version),
    FOREIGN KEY(owner_id,space_id,memory_id,memory_rev) REFERENCES memories(owner_id,space_id,memory_id,revision),
    CHECK((domain='session')=(session_id IS NOT NULL)),
    CHECK((domain='bot')=(bot_id IS NOT NULL) AND (domain='bot')=(binding_rev IS NOT NULL)
        AND (domain='bot')=(version IS NOT NULL)),
    CHECK((kind='memory')=(action IN ('memory.correct','memory.revoke'))),
    CHECK((kind='memory')=(memory_id IS NOT NULL) AND (kind='memory')=(memory_rev IS NOT NULL)),
    CHECK(kind='memory' OR domain<>'personal'),
    CHECK(action NOT IN ('memory.revoke','learning.withdraw') OR expected>0)
) STRICT;
CREATE TRIGGER learning_decision_admit BEFORE INSERT ON learning_decision
WHEN NEW.expected<>coalesce((SELECT max(revision) FROM learning_decision
   WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND target=NEW.target),0)
 OR (NEW.domain='personal' AND NOT EXISTS(SELECT 1 FROM personal_home
   WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id))
 OR EXISTS(SELECT 1 FROM learning_decision d WHERE d.owner_id=NEW.owner_id AND d.space_id=NEW.space_id
   AND d.target=NEW.target AND (d.kind<>NEW.kind OR d.domain<>NEW.domain OR d.bot_id IS NOT NEW.bot_id
    OR d.binding_rev IS NOT NEW.binding_rev OR d.version IS NOT NEW.version
    OR d.session_id IS NOT NEW.session_id OR d.memory_id IS NOT NEW.memory_id))
 OR EXISTS(SELECT 1 FROM json_each(NEW.draft_json) WHERE key NOT IN ('content','scope','conditions','restrictions')
     OR type<>'text')
 OR (SELECT count(*) FROM json_each(NEW.draft_json))<>(SELECT count(DISTINCT key) FROM json_each(NEW.draft_json))
 OR json_type(NEW.draft_json,'$.content') IS NOT 'text' OR length(trim(json_extract(NEW.draft_json,'$.content')))=0
 OR NEW.result_digest IS NOT ctsk9_sha256(json_array(NEW.domain,NEW.kind,NEW.target,NEW.revision,
     NEW.action,NEW.request_digest,NEW.decision_digest,NEW.draft_json))
BEGIN SELECT RAISE(ABORT,'invalid learning decision'); END;

-- First evidence is immutable. Supersession never rewrites the reviewed task.
CREATE TABLE learning_credit(
    owner_id TEXT NOT NULL,space_id TEXT NOT NULL,root_id TEXT NOT NULL,task_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('task','method','memory','role')),
    subject TEXT NOT NULL CHECK(length(subject)=64),version TEXT NOT NULL CHECK(length(version)>0),
    rev INTEGER NOT NULL CHECK(rev>0),decision TEXT NOT NULL CHECK(decision IN ('grant','oppose','withdraw')),
    target TEXT NOT NULL,revision INTEGER NOT NULL,
    event_id TEXT NOT NULL, acceptance_revision INTEGER NOT NULL,evaluation_revision INTEGER NOT NULL,
    evidence_digest TEXT NOT NULL CHECK(length(evidence_digest)=64), candidate TEXT NOT NULL,use_id TEXT,
    PRIMARY KEY(owner_id,space_id,root_id,kind,subject,version,rev),
    UNIQUE(owner_id,space_id,target,revision),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,target,revision) REFERENCES learning_decision(owner_id,space_id,target,revision),
    FOREIGN KEY(owner_id,space_id,candidate) REFERENCES evidence_candidates(owner_id,space_id,candidate_id),
    FOREIGN KEY(owner_id,space_id,event_id) REFERENCES feedback_events(owner_id,space_id,event_id),
    FOREIGN KEY(owner_id,space_id,use_id) REFERENCES method_use(owner_id,space_id,use_id),
    CHECK((kind='method')=(use_id IS NOT NULL))
) STRICT;
CREATE INDEX learning_upstream ON learning_credit(owner_id,space_id,event_id,task_id);
CREATE VIEW learning_accepted AS
SELECT r.* FROM review_live r
WHERE r.outcome='accepted' AND EXISTS(SELECT 1 FROM active_artifact_evidence a
   WHERE a.owner_id=r.owner_id AND a.space_id=r.space_id AND a.source_event_id=r.event_id)
AND NOT EXISTS(SELECT 1 FROM artifact_outputs o WHERE o.owner_id=r.owner_id AND o.space_id=r.space_id
   AND o.task_id=r.task_id AND o.attempt=r.acceptance_revision AND NOT EXISTS(
   SELECT 1 FROM deliverables d WHERE d.owner_id=o.owner_id AND d.space_id=o.space_id
   AND d.deliverable_id=o.deliverable_id AND d.version=o.version AND d.state='ready'));
CREATE TRIGGER learning_credit_admit BEFORE INSERT ON learning_credit
WHEN NEW.rev<>1+coalesce((SELECT max(rev) FROM learning_credit WHERE owner_id=NEW.owner_id
  AND space_id=NEW.space_id AND root_id=NEW.root_id AND kind=NEW.kind AND subject=NEW.subject AND version=NEW.version),0)
 OR EXISTS(SELECT 1 FROM learning_credit c WHERE c.owner_id=NEW.owner_id AND c.space_id=NEW.space_id
    AND c.root_id=NEW.root_id AND c.kind=NEW.kind AND c.subject=NEW.subject AND c.version=NEW.version
    AND c.revision>=NEW.revision)
 OR NOT EXISTS(SELECT 1 FROM evidence_candidates c JOIN learning_decision d USING(owner_id,space_id)
    JOIN tasks t ON t.owner_id=c.owner_id AND t.space_id=c.space_id AND t.task_id=NEW.task_id
    WHERE c.owner_id=NEW.owner_id AND c.space_id=NEW.space_id AND c.candidate_id=NEW.candidate
      AND c.signal='learning.subject.v1' AND c.privacy_mode='local_only'
      AND c.target_ref=ctsk9_sha256(json_array(NEW.kind,NEW.subject,NEW.version))
      AND c.independence_key=ctsk9_sha256(json_array(NEW.owner_id,NEW.space_id,NEW.root_id))
      AND d.target=NEW.target AND d.revision=NEW.revision AND d.action='learning.propose'
      AND d.kind='attribution' AND (d.domain='project' OR (d.domain='session' AND d.session_id=t.session_id)
         OR (d.domain='bot' AND EXISTS(SELECT 1 FROM assignment x WHERE x.owner_id=d.owner_id
             AND x.space_id=d.space_id AND x.task_id=t.task_id AND x.bot_id=d.bot_id
             AND x.binding_rev=d.binding_rev AND x.version=d.version)))
      -- Keep the object-wide candidate key above. Decisions and their
      -- downstream dependencies follow one independent root's key K only.
      AND d.target=ctsk9_sha256(json_array(NEW.owner_id,NEW.space_id,NEW.root_id,
                                            NEW.kind,NEW.subject,NEW.version))
      AND d.revision=(SELECT max(revision) FROM learning_decision
       WHERE owner_id=d.owner_id AND space_id=d.space_id AND target=d.target)
      AND (NEW.rev>1 OR c.source_event_id=NEW.event_id))
 OR NOT EXISTS(SELECT 1 FROM learning_accepted a WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id
    AND a.task_id=NEW.task_id AND a.event_id=NEW.event_id AND a.root_id=NEW.root_id
    AND a.acceptance_revision=NEW.acceptance_revision AND a.evaluation_revision=NEW.evaluation_revision
    AND a.evidence_digest=NEW.evidence_digest)
 OR (NEW.use_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM method_use_eligible u
    JOIN assignment_method m USING(owner_id,space_id,assignment_id,ordinal)
    WHERE u.owner_id=NEW.owner_id AND u.space_id=NEW.space_id AND u.use_id=NEW.use_id AND u.task_id=NEW.task_id
    AND NEW.subject=ctsk9_sha256(json_array(m.kind,m.object_id)) AND NEW.version=json_array(m.method_version,m.digest)))
BEGIN SELECT RAISE(ABORT,'unverified contribution'); END;
CREATE VIEW learning_current AS SELECT c.* FROM learning_credit c JOIN learning_accepted a
USING(owner_id,space_id,task_id,event_id,root_id,acceptance_revision,evaluation_revision,evidence_digest)
WHERE c.decision='grant' AND NOT EXISTS(SELECT 1 FROM learning_credit n WHERE n.owner_id=c.owner_id
    AND n.space_id=c.space_id AND n.root_id=c.root_id AND n.kind=c.kind AND n.subject=c.subject
    AND n.version=c.version AND n.rev>c.rev)
AND NOT EXISTS(SELECT 1 FROM learning_decision n WHERE n.owner_id=c.owner_id AND n.space_id=c.space_id
    AND n.target=c.target AND n.revision>c.revision AND n.action='learning.withdraw')
AND (c.use_id IS NULL OR EXISTS(SELECT 1 FROM method_use_eligible u
    WHERE u.owner_id=c.owner_id AND u.space_id=c.space_id AND u.use_id=c.use_id));

-- Immutable dependency edges. The consumer is inserted last. A source must
-- already exist; a batch cannot create a cycle by deferring both ends.
CREATE TABLE learning_input(
    owner_id TEXT NOT NULL,space_id TEXT NOT NULL,target TEXT NOT NULL,revision INTEGER NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 8),
    source TEXT NOT NULL CHECK(source<>target),source_rev INTEGER NOT NULL,
    purpose TEXT NOT NULL CHECK(purpose IN ('derive','evidence','restrict')),
    source_digest TEXT NOT NULL CHECK(length(source_digest)=64),
    permission_epoch INTEGER NOT NULL CHECK(permission_epoch>0),
    PRIMARY KEY(owner_id,space_id,target,revision,ordinal),
    UNIQUE(owner_id,space_id,target,revision,source,source_rev),
    FOREIGN KEY(owner_id,space_id,target,revision)
        REFERENCES learning_decision(owner_id,space_id,target,revision) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,source,source_rev)
        REFERENCES learning_decision(owner_id,space_id,target,revision)
) STRICT;
CREATE INDEX learning_consumers ON learning_input(owner_id,space_id,source,source_rev);
CREATE TRIGGER learning_input_admit BEFORE INSERT ON learning_input
WHEN EXISTS(SELECT 1 FROM learning_decision WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
        AND target=NEW.target AND revision=NEW.revision)
 OR NEW.ordinal<>1+(SELECT count(*) FROM learning_input WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
        AND target=NEW.target AND revision=NEW.revision)
 OR NOT EXISTS(SELECT 1 FROM learning_decision d WHERE d.owner_id=NEW.owner_id AND d.space_id=NEW.space_id
        AND d.target=NEW.source AND d.revision=NEW.source_rev AND d.result_digest=NEW.source_digest
        AND d.policy_revision=NEW.permission_epoch AND d.action IN ('learning.propose','memory.correct'))
 OR EXISTS(SELECT 1 FROM learning_blocked WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
        AND target=NEW.source AND revision=NEW.source_rev)
BEGIN SELECT RAISE(ABORT,'unverified dependency'); END;
CREATE TRIGGER learning_graph BEFORE INSERT ON learning_decision
WHEN EXISTS(SELECT 1 FROM learning_input i JOIN learning_decision d ON d.owner_id=i.owner_id
    AND d.space_id=i.space_id AND d.target=i.source AND d.revision=i.source_rev
    WHERE i.owner_id=NEW.owner_id AND i.space_id=NEW.space_id AND i.target=NEW.target AND i.revision=NEW.revision
      AND (d.domain<>NEW.domain OR d.bot_id IS NOT NEW.bot_id OR d.binding_rev IS NOT NEW.binding_rev
           OR d.session_id IS NOT NEW.session_id OR d.policy_revision<>NEW.policy_revision
           OR EXISTS(SELECT 1 FROM learning_blocked b WHERE b.owner_id=i.owner_id AND b.space_id=i.space_id
                     AND b.target=i.source AND b.revision=i.source_rev)))
 OR (WITH RECURSIVE deps(obj,rev,depth) AS (
    SELECT NEW.target,NEW.revision,0 UNION
    SELECT i.source,i.source_rev,d.depth+1 FROM deps d JOIN learning_input i
    ON i.owner_id=NEW.owner_id AND i.space_id=NEW.space_id AND i.target=d.obj AND i.revision=d.rev
    WHERE d.depth<=16 LIMIT 4097)
    SELECT max(depth)>16 OR count(*)>4096 OR count(DISTINCT json_array(obj,rev))>256
        OR max(depth>0 AND obj=NEW.target) FROM deps)
BEGIN SELECT RAISE(ABORT,'dependency scope or graph limit'); END;
CREATE VIEW learning_blocked AS
WITH RECURSIVE lost(owner_id,space_id,target,revision) AS (
    SELECT d.owner_id,d.space_id,d.target,d.revision FROM learning_decision d
    WHERE d.action IN ('learning.withdraw','memory.revoke')
       OR EXISTS(SELECT 1 FROM learning_decision n WHERE n.owner_id=d.owner_id AND n.space_id=d.space_id
                 AND n.target=d.target AND n.revision>d.revision)
       OR (d.kind='attribution' AND NOT EXISTS(SELECT 1 FROM learning_current c WHERE c.owner_id=d.owner_id
           AND c.space_id=d.space_id AND c.target=d.target AND c.revision=d.revision))
    UNION
    SELECT i.owner_id,i.space_id,i.target,i.revision FROM lost l JOIN learning_input i
      ON i.owner_id=l.owner_id AND i.space_id=l.space_id AND i.source=l.target AND i.source_rev=l.revision
) SELECT * FROM lost;

CREATE TRIGGER review_baseline_update BEFORE UPDATE ON review_baseline
BEGIN SELECT RAISE(ABORT,'immutable review_baseline'); END;
CREATE TRIGGER review_baseline_delete BEFORE DELETE ON review_baseline
BEGIN SELECT RAISE(ABORT,'immutable review_baseline'); END;
CREATE TRIGGER review_legacy_root_update BEFORE UPDATE ON review_legacy_root
BEGIN SELECT RAISE(ABORT,'immutable review_legacy_root'); END;
CREATE TRIGGER review_legacy_root_delete BEFORE DELETE ON review_legacy_root
BEGIN SELECT RAISE(ABORT,'immutable review_legacy_root'); END;
CREATE TRIGGER review_seen_update BEFORE UPDATE ON review_seen
BEGIN SELECT RAISE(ABORT,'immutable review_seen'); END;
CREATE TRIGGER review_seen_delete BEFORE DELETE ON review_seen
BEGIN SELECT RAISE(ABORT,'immutable review_seen'); END;
CREATE TRIGGER review_pair_update BEFORE UPDATE ON review_pair
BEGIN SELECT RAISE(ABORT,'immutable review_pair'); END;
CREATE TRIGGER review_pair_delete BEFORE DELETE ON review_pair
BEGIN SELECT RAISE(ABORT,'immutable review_pair'); END;
CREATE TRIGGER learning_decision_update BEFORE UPDATE ON learning_decision
BEGIN SELECT RAISE(ABORT,'immutable learning_decision'); END;
CREATE TRIGGER learning_decision_delete BEFORE DELETE ON learning_decision
BEGIN SELECT RAISE(ABORT,'immutable learning_decision'); END;
CREATE TRIGGER learning_credit_update BEFORE UPDATE ON learning_credit
BEGIN SELECT RAISE(ABORT,'immutable learning_credit'); END;
CREATE TRIGGER learning_credit_delete BEFORE DELETE ON learning_credit
BEGIN SELECT RAISE(ABORT,'immutable learning_credit'); END;
CREATE TRIGGER learning_input_update BEFORE UPDATE ON learning_input
BEGIN SELECT RAISE(ABORT,'immutable learning_input'); END;
CREATE TRIGGER learning_input_delete BEFORE DELETE ON learning_input
BEGIN SELECT RAISE(ABORT,'immutable learning_input'); END;
