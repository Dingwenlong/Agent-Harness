-- CTSK 10 candidate. The workspace is the authenticated home of this file.
-- A workspace operation uses the empty scope discriminator (never a project).
-- Its receipt is append-only. Deferred reverse links require its named effect
-- in the same commit, including actions with no task or model grant.
CREATE TABLE bot_operation(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    registration_id TEXT NOT NULL CHECK(length(registration_id) BETWEEN 1 AND 128),
    action TEXT NOT NULL, op_key TEXT NOT NULL CHECK(length(op_key)=32 AND op_key NOT GLOB '*[^0-9a-f]*'),
    op_ref TEXT NOT NULL UNIQUE CHECK(length(op_ref)=64 AND op_ref NOT GLOB '*[^0-9a-f]*'),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64 AND request_digest NOT GLOB '*[^0-9a-f]*'),
    target_id TEXT NOT NULL CHECK(length(target_id) BETWEEN 1 AND 128),
    expected_revision INTEGER NOT NULL CHECK(expected_revision>=0),
    decision_digest TEXT NOT NULL UNIQUE CHECK(length(decision_digest)=64 AND decision_digest NOT GLOB '*[^0-9a-f]*'),
    accepted_ms INTEGER NOT NULL CHECK(accepted_ms>0),
    project TEXT GENERATED ALWAYS AS (nullif(space_id,'')) STORED,
    created TEXT GENERATED ALWAYS AS (CASE WHEN action='bot.create' THEN op_ref END) STORED,
    saved TEXT GENERATED ALWAYS AS (CASE WHEN action='bot.revision.save' THEN op_ref END) STORED,
    published TEXT GENERATED ALWAYS AS (CASE WHEN action='bot.revision.publish' THEN op_ref END) STORED,
    tested TEXT GENERATED ALWAYS AS (CASE WHEN action='bot.trial' THEN op_ref END) STORED,
    enabled TEXT GENERATED ALWAYS AS (CASE WHEN action='bot.binding.enable' THEN op_ref END) STORED,
    assigned TEXT GENERATED ALWAYS AS (CASE WHEN action='assignment.request' THEN op_ref END) STORED,
    controlled TEXT GENERATED ALWAYS AS (CASE WHEN action IN (
        'bot.pause','bot.resume','bot.archive','bot.restore',
        'bot.binding.pause','bot.binding.resume','bot.binding.revoke') THEN op_ref END) STORED,
    CHECK((space_id='' AND action IN ('bot.create','bot.revision.save','bot.revision.publish',
        'bot.pause','bot.resume','bot.archive','bot.restore'))
       OR (space_id<>'' AND action IN ('bot.trial','bot.binding.enable','bot.binding.pause',
        'bot.binding.resume','bot.binding.revoke','assignment.request'))),
    PRIMARY KEY(owner_id,space_id,registration_id,action,op_key),
    UNIQUE(owner_id,space_id,op_ref),
    FOREIGN KEY(owner_id,project) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,bot_id) REFERENCES bot_profile(owner_id,bot_id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(created) REFERENCES bot_profile(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(saved) REFERENCES bot_draft(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(published) REFERENCES bot_revision(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(controlled) REFERENCES bot_control(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(tested) REFERENCES bot_trial(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(enabled) REFERENCES bot_binding_revision(op_ref) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(owner_id,space_id,assigned) REFERENCES assignment(owner_id,space_id,op_ref)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE TRIGGER bot_operation_scope BEFORE INSERT ON bot_operation
WHEN NOT EXISTS(SELECT 1 FROM personal_home WHERE owner_id=NEW.owner_id)
BEGIN SELECT RAISE(ABORT,'not home owner'); END;
CREATE TRIGGER bot_operation_fixed BEFORE UPDATE ON bot_operation BEGIN SELECT RAISE(ABORT,'fixed operation'); END;
CREATE TRIGGER bot_operation_keep BEFORE DELETE ON bot_operation BEGIN SELECT RAISE(ABORT,'keep operation'); END;

CREATE TABLE bot_profile(
    owner_id TEXT NOT NULL, bot_id TEXT NOT NULL CHECK(length(bot_id)=32 AND bot_id NOT GLOB '*[^0-9a-f]*'),
    label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 64),
    display_rev INTEGER NOT NULL DEFAULT 1 CHECK(display_rev>0),
    head_version INTEGER NOT NULL DEFAULT 0 CHECK(head_version>=0),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','paused','archived')),
    control_epoch INTEGER NOT NULL DEFAULT 1 CHECK(control_epoch>0),
    op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,bot_id)
) STRICT;
CREATE TRIGGER bot_create BEFORE INSERT ON bot_profile
WHEN NEW.head_version<>0 OR NEW.control_epoch<>1 OR NEW.status<>'active' OR NEW.display_rev<>1
  OR NOT EXISTS(SELECT 1 FROM bot_operation WHERE created=NEW.op_ref AND owner_id=NEW.owner_id
        AND bot_id=NEW.bot_id AND target_id=NEW.bot_id AND expected_revision=0)
BEGIN SELECT RAISE(ABORT,'invalid profile'); END;
CREATE TRIGGER bot_profile_keep BEFORE DELETE ON bot_profile BEGIN SELECT RAISE(ABORT,'keep profile'); END;

-- Drafts are revisioned snapshots, so a published version never reads a mutable draft.
CREATE TABLE bot_draft(
    owner_id TEXT NOT NULL, bot_id TEXT NOT NULL, draft_id TEXT NOT NULL,
    draft_rev INTEGER NOT NULL CHECK(draft_rev>0), base_version INTEGER NOT NULL CHECK(base_version>=0),
    role_json TEXT NOT NULL CHECK(json_valid(role_json) AND json_type(role_json,'$.boundary') IS 'object'
        AND json_type(role_json,'$.requirements') IS 'array' AND json_type(role_json,'$.deliverable') IS 'text'
        AND json_type(role_json,'$.role') IS 'text' AND json_type(role_json,'$.instructions') IS 'text'),
    instruction_revision INTEGER NOT NULL CHECK(instruction_revision>0),
    digest TEXT NOT NULL, op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,bot_id,draft_id,draft_rev),
    FOREIGN KEY(owner_id,bot_id) REFERENCES bot_profile(owner_id,bot_id)
) STRICT;
CREATE TRIGGER bot_draft_cas BEFORE INSERT ON bot_draft
WHEN NEW.digest IS NOT ctsk9_sha256(json_array(NEW.instruction_revision,NEW.role_json))
 OR EXISTS(SELECT 1 FROM bot_revision r WHERE r.owner_id=NEW.owner_id AND r.bot_id=NEW.bot_id
      AND r.draft_id=NEW.draft_id)
 OR NOT EXISTS(SELECT 1 FROM bot_profile b JOIN bot_operation o USING(owner_id,bot_id)
    WHERE b.owner_id=NEW.owner_id AND b.bot_id=NEW.bot_id AND b.head_version=NEW.base_version
      AND b.status<>'archived' AND o.saved=NEW.op_ref AND o.target_id=NEW.draft_id
      AND o.expected_revision=NEW.draft_rev-1)
 OR NEW.draft_rev<>1+coalesce((SELECT max(draft_rev) FROM bot_draft WHERE owner_id=NEW.owner_id
       AND bot_id=NEW.bot_id AND draft_id=NEW.draft_id),0)
BEGIN SELECT RAISE(ABORT,'stale draft'); END;
CREATE TRIGGER bot_draft_fixed BEFORE UPDATE ON bot_draft BEGIN SELECT RAISE(ABORT,'fixed draft'); END;
CREATE TRIGGER bot_draft_keep BEFORE DELETE ON bot_draft BEGIN SELECT RAISE(ABORT,'keep draft'); END;

-- Local and model trials have the same frozen inputs. Only a model trial can
-- reserve a call. The positive and denied probes must both have evidence.
CREATE VIEW bot_trial_project AS
SELECT g.owner_id,g.space_id,g.generation AS project_epoch,coalesce(p.revision,1) AS policy_revision,
    (p.revision IS NULL OR (json_type(p.policy,'$.no_model') IS 'false'
        AND json_extract(p.policy,'$.required') IS '')) AS model_enabled
FROM submission_gates g JOIN spaces s USING(owner_id,space_id)
LEFT JOIN task_profiles p ON p.owner_id=g.owner_id AND p.space_id=g.space_id
  AND p.revision=(SELECT max(x.revision) FROM task_profiles x
      WHERE x.owner_id=g.owner_id AND x.space_id=g.space_id)
WHERE g.enabled=1 AND s.deleted_at_ms IS NULL AND g.owner_id=(SELECT owner_id FROM personal_home);
CREATE TABLE bot_trial(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL, trial_id TEXT NOT NULL,
    draft_id TEXT NOT NULL, draft_rev INTEGER NOT NULL, profile_epoch INTEGER NOT NULL,
    binding_epoch INTEGER NOT NULL CHECK(binding_epoch>=0),
    project_epoch INTEGER NOT NULL, policy_revision INTEGER NOT NULL,
    config_json TEXT NOT NULL CHECK(json_valid(config_json) AND json_type(config_json,'$.dependencies') IS 'array'
        AND json_type(config_json,'$.instructions') IS 'text' AND json_type(config_json,'$.actions') IS 'array'
        AND json_type(config_json,'$.budget.max_calls') IS 'integer' AND json_extract(config_json,'$.budget.max_calls')>0
        AND json_type(config_json,'$.route') IS 'object'),
    config_digest TEXT NOT NULL, sample_digest TEXT NOT NULL CHECK(length(sample_digest)=64),
    channel TEXT NOT NULL CHECK(channel IN ('local','model')),
    expires_ms INTEGER NOT NULL, op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,space_id,trial_id),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id),
    FOREIGN KEY(owner_id,bot_id,draft_id,draft_rev) REFERENCES bot_draft(owner_id,bot_id,draft_id,draft_rev)
) STRICT;
CREATE VIEW bot_trial_current AS
SELECT t.* FROM bot_trial t JOIN bot_trial_project p USING(owner_id,space_id,project_epoch,policy_revision)
WHERE (t.channel='local' OR p.model_enabled=1)
  AND t.draft_rev=(SELECT max(draft_rev) FROM bot_draft d
    WHERE d.owner_id=t.owner_id AND d.bot_id=t.bot_id AND d.draft_id=t.draft_id);
CREATE TRIGGER bot_trial_admit BEFORE INSERT ON bot_trial
WHEN NEW.config_digest IS NOT ctsk9_sha256(NEW.config_json)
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
CREATE TRIGGER bot_trial_validate AFTER INSERT ON bot_trial
WHEN NOT EXISTS(SELECT 1 FROM bot_trial_current WHERE owner_id=NEW.owner_id
    AND space_id=NEW.space_id AND trial_id=NEW.trial_id)
BEGIN SELECT RAISE(ABORT,'stale trial scope'); END;
CREATE TRIGGER bot_trial_fixed BEFORE UPDATE ON bot_trial BEGIN SELECT RAISE(ABORT,'fixed trial'); END;
CREATE TRIGGER bot_trial_keep BEFORE DELETE ON bot_trial BEGIN SELECT RAISE(ABORT,'keep trial'); END;

-- owner/request_id is the same namespace as personal_inference.owner_id/task_id.
-- Distinct aborts let the writer distinguish a reused key from an occupied lane.
CREATE TABLE bot_trial_call(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, trial_id TEXT NOT NULL,
    request_id TEXT NOT NULL CHECK(length(request_id)=32 AND request_id NOT GLOB '*[^0-9a-f]*'),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64 AND request_digest NOT GLOB '*[^0-9a-f]*'),
    route_digest TEXT NOT NULL CHECK(length(route_digest)=64), reservation_ref TEXT NOT NULL UNIQUE,
    started_ms INTEGER NOT NULL CHECK(started_ms>0),
    status TEXT NOT NULL DEFAULT 'running' CHECK(status IN ('running','completed','failed','interrupted','stopped')),
    receipt_digest TEXT, finished_ms INTEGER, usage_json TEXT,
    CHECK((status='running' AND receipt_digest IS NULL AND finished_ms IS NULL AND usage_json IS NULL)
       OR (status<>'running' AND receipt_digest IS NOT NULL AND length(receipt_digest)=64
           AND finished_ms IS NOT NULL AND finished_ms>=started_ms AND usage_json IS NOT NULL
           AND json_valid(usage_json) AND json_type(usage_json)='object')),
    PRIMARY KEY(owner_id,request_id), UNIQUE(owner_id,space_id,trial_id),
    FOREIGN KEY(owner_id,space_id,trial_id) REFERENCES bot_trial(owner_id,space_id,trial_id)
) STRICT;
CREATE UNIQUE INDEX bot_trial_single_active ON bot_trial_call(owner_id) WHERE status='running';
CREATE TRIGGER bot_trial_claim BEFORE INSERT ON bot_trial_call
BEGIN
    SELECT RAISE(ABORT,'bot_request_conflict') WHERE EXISTS(
        SELECT 1 FROM personal_inference WHERE owner_id=NEW.owner_id AND task_id=NEW.request_id
        UNION ALL SELECT 1 FROM bot_trial_call WHERE owner_id=NEW.owner_id AND request_id=NEW.request_id);
    SELECT RAISE(ABORT,'bot_owner_busy') WHERE EXISTS(
        SELECT 1 FROM personal_inference WHERE owner_id=NEW.owner_id AND status='running'
        UNION ALL SELECT 1 FROM bot_trial_call WHERE owner_id=NEW.owner_id AND status='running');
    SELECT RAISE(ABORT,'invalid trial call') WHERE NEW.status<>'running' OR NOT EXISTS(
        SELECT 1 FROM bot_trial_current t JOIN bot_operation o USING(op_ref)
        JOIN bot_profile p ON p.owner_id=t.owner_id AND p.bot_id=t.bot_id
        WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.trial_id=NEW.trial_id
          AND t.channel='model' AND p.status='active' AND p.control_epoch=t.profile_epoch
          AND t.binding_epoch=coalesce((SELECT control_epoch FROM bot_binding b
             WHERE b.owner_id=t.owner_id AND b.space_id=t.space_id AND b.bot_id=t.bot_id),0)
          AND NOT EXISTS(SELECT 1 FROM bot_trial_result r WHERE r.owner_id=t.owner_id
             AND r.space_id=t.space_id AND r.trial_id=t.trial_id)
          AND NEW.started_ms>=o.accepted_ms AND NEW.started_ms<t.expires_ms
          AND NEW.route_digest=ctsk9_sha256(json_extract(t.config_json,'$.route')));
END;
CREATE TRIGGER bot_inference_claim BEFORE INSERT ON personal_inference
BEGIN
    SELECT RAISE(ABORT,'bot_request_conflict') WHERE EXISTS(
        SELECT 1 FROM bot_trial_call WHERE owner_id=NEW.owner_id AND request_id=NEW.task_id);
    SELECT RAISE(ABORT,'bot_owner_busy') WHERE EXISTS(
        SELECT 1 FROM bot_trial_call WHERE owner_id=NEW.owner_id AND status='running');
END;
-- Re-entry into running is already forbidden by personal_inference_finish.
CREATE TRIGGER bot_inference_restart BEFORE UPDATE OF status ON personal_inference
WHEN NEW.status='running' AND OLD.status<>'running'
BEGIN SELECT RAISE(ABORT,'no inference restart'); END;
CREATE TRIGGER bot_trial_call_finish BEFORE UPDATE ON bot_trial_call
WHEN OLD.status<>'running' OR NEW.status='running' OR NEW.owner_id<>OLD.owner_id
  OR NEW.space_id<>OLD.space_id OR NEW.trial_id<>OLD.trial_id OR NEW.request_id<>OLD.request_id
  OR NEW.request_digest<>OLD.request_digest OR NEW.route_digest<>OLD.route_digest
  OR NEW.reservation_ref<>OLD.reservation_ref OR NEW.started_ms<>OLD.started_ms
BEGIN SELECT RAISE(ABORT,'invalid trial settlement'); END;
CREATE TRIGGER bot_trial_call_keep BEFORE DELETE ON bot_trial_call BEGIN SELECT RAISE(ABORT,'keep trial call'); END;

CREATE TABLE bot_trial_result(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, trial_id TEXT NOT NULL,
    actual_digest TEXT NOT NULL CHECK(length(actual_digest)=64),
    positive_digest TEXT NOT NULL CHECK(length(positive_digest)=64),
    denied_digest TEXT NOT NULL CHECK(length(denied_digest)=64),
    verdict TEXT NOT NULL CHECK(verdict IN ('verified','failed')),
    checked_ms INTEGER NOT NULL CHECK(checked_ms>0), gaps_json TEXT NOT NULL CHECK(json_valid(gaps_json)),
    PRIMARY KEY(owner_id,space_id,trial_id),
    FOREIGN KEY(owner_id,space_id,trial_id) REFERENCES bot_trial(owner_id,space_id,trial_id)
) STRICT;
CREATE TRIGGER bot_trial_verified BEFORE INSERT ON bot_trial_result
WHEN NEW.verdict='verified' AND NOT EXISTS(
    SELECT 1 FROM bot_trial_current t JOIN bot_operation o USING(op_ref)
    WHERE t.owner_id=NEW.owner_id AND t.space_id=NEW.space_id AND t.trial_id=NEW.trial_id
      AND NEW.checked_ms>=o.accepted_ms AND NEW.checked_ms<t.expires_ms AND NEW.actual_digest=t.config_digest
      AND NEW.gaps_json='[]' AND NEW.positive_digest<>NEW.denied_digest
      AND (t.channel='local' OR EXISTS(SELECT 1 FROM bot_trial_call c WHERE c.owner_id=t.owner_id
          AND c.space_id=t.space_id AND c.trial_id=t.trial_id AND c.status='completed'
          AND c.finished_ms<=NEW.checked_ms)))
BEGIN SELECT RAISE(ABORT,'trial not verified'); END;
CREATE TRIGGER bot_trial_result_fixed BEFORE UPDATE ON bot_trial_result BEGIN SELECT RAISE(ABORT,'fixed trial result'); END;
CREATE TRIGGER bot_trial_result_keep BEFORE DELETE ON bot_trial_result BEGIN SELECT RAISE(ABORT,'keep trial result'); END;

CREATE TABLE bot_revision(
    owner_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK(version>0), parent_version INTEGER NOT NULL CHECK(parent_version=version-1),
    draft_id TEXT NOT NULL, draft_rev INTEGER NOT NULL, trial_space TEXT NOT NULL, trial_id TEXT NOT NULL,
    op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,bot_id,version),
    FOREIGN KEY(owner_id,bot_id,draft_id,draft_rev) REFERENCES bot_draft(owner_id,bot_id,draft_id,draft_rev),
    FOREIGN KEY(owner_id,trial_space,trial_id) REFERENCES bot_trial_result(owner_id,space_id,trial_id)
) STRICT;
CREATE TRIGGER bot_publish BEFORE INSERT ON bot_revision
WHEN NOT EXISTS(
    SELECT 1 FROM bot_profile p JOIN bot_operation o USING(owner_id,bot_id)
    JOIN bot_trial_current t USING(owner_id,bot_id) JOIN bot_trial_result r
      ON r.owner_id=t.owner_id AND r.space_id=t.space_id AND r.trial_id=t.trial_id
    JOIN bot_draft d ON d.owner_id=t.owner_id AND d.bot_id=t.bot_id
         AND d.draft_id=t.draft_id AND d.draft_rev=t.draft_rev
    WHERE p.owner_id=NEW.owner_id AND p.bot_id=NEW.bot_id AND p.status='active'
      AND p.head_version=NEW.parent_version AND p.control_epoch=t.profile_epoch
      AND o.published=NEW.op_ref AND o.expected_revision=p.head_version AND o.target_id=p.bot_id
      AND t.space_id=NEW.trial_space AND t.trial_id=NEW.trial_id AND r.verdict='verified'
      AND r.checked_ms<=o.accepted_ms AND o.accepted_ms<t.expires_ms
      AND t.draft_id=NEW.draft_id AND t.draft_rev=NEW.draft_rev AND d.base_version=NEW.parent_version
      AND t.binding_epoch=coalesce((SELECT control_epoch FROM bot_binding b
         WHERE b.owner_id=t.owner_id AND b.space_id=t.space_id AND b.bot_id=t.bot_id),0))
BEGIN SELECT RAISE(ABORT,'not publishable'); END;
CREATE TRIGGER bot_published AFTER INSERT ON bot_revision BEGIN
    UPDATE bot_profile SET head_version=NEW.version WHERE owner_id=NEW.owner_id AND bot_id=NEW.bot_id;
END;
CREATE TRIGGER bot_revision_fixed BEFORE UPDATE ON bot_revision BEGIN SELECT RAISE(ABORT,'fixed revision'); END;
CREATE TRIGGER bot_revision_keep BEFORE DELETE ON bot_revision BEGIN SELECT RAISE(ABORT,'keep revision'); END;

-- A binding revision refers to the immutable project's trial configuration.
-- The active pointer stays at the previous verified version until read #1.
CREATE TABLE bot_binding_revision(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    binding_rev INTEGER NOT NULL CHECK(binding_rev>0), version INTEGER NOT NULL,
    trial_id TEXT NOT NULL, config_digest TEXT NOT NULL, op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,space_id,bot_id,binding_rev),
    UNIQUE(owner_id,space_id,bot_id,binding_rev,version),
    UNIQUE(owner_id,space_id,trial_id),
    FOREIGN KEY(owner_id,bot_id,version) REFERENCES bot_revision(owner_id,bot_id,version),
    FOREIGN KEY(owner_id,space_id,trial_id) REFERENCES bot_trial_result(owner_id,space_id,trial_id)
) STRICT;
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
      AND v.version=NEW.version AND p.status='active' AND p.control_epoch=t.profile_epoch
      AND o.enabled=NEW.op_ref AND o.target_id=t.bot_id AND r.checked_ms<=o.accepted_ms
      AND o.accepted_ms<t.expires_ms AND o.expected_revision=t.binding_epoch
      AND t.binding_epoch=coalesce(b.control_epoch,0) AND coalesce(b.status,'new') NOT IN ('pending','applied_unverified','paused'))
BEGIN SELECT RAISE(ABORT,'binding not verified'); END;
CREATE TRIGGER bot_binding_revision_fixed BEFORE UPDATE ON bot_binding_revision BEGIN SELECT RAISE(ABORT,'fixed binding revision'); END;
CREATE TRIGGER bot_binding_revision_keep BEFORE DELETE ON bot_binding_revision BEGIN SELECT RAISE(ABORT,'keep binding revision'); END;

CREATE TABLE bot_binding(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    binding_rev INTEGER, change_rev INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending','applied_unverified','verified','paused','revoked','failed')),
    control_epoch INTEGER NOT NULL CHECK(control_epoch>0),
    grant_epoch INTEGER NOT NULL CHECK(grant_epoch>0),
    CHECK(status NOT IN ('applied_unverified','verified') OR binding_rev IS NOT NULL),
    CHECK(status NOT IN ('failed','revoked') OR binding_rev IS NULL),
    PRIMARY KEY(owner_id,space_id,bot_id),
    FOREIGN KEY(owner_id,space_id,bot_id,binding_rev)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev),
    FOREIGN KEY(owner_id,space_id,bot_id,change_rev)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev)
) STRICT;
CREATE INDEX bot_bound_projects ON bot_binding(owner_id,bot_id,space_id);
CREATE TRIGGER bot_binding_keep BEFORE DELETE ON bot_binding BEGIN SELECT RAISE(ABORT,'keep binding'); END;

-- Stage changes are append-only, keyed by the immutable enable operation's
-- binding revision. The writer must take a fresh post-commit snapshot for each
-- read. Failed stages 1/2 clear the pointer. A verified predecessor can be
-- re-applied at 3 and re-verified at 4 without rewinding change or grant epochs.
-- The schema constrains order, content and ownership, not OS connections.
CREATE TABLE bot_activation(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL, change_rev INTEGER NOT NULL,
    stage INTEGER NOT NULL CHECK(stage BETWEEN 0 AND 4), previous_rev INTEGER,
    checked_ms INTEGER NOT NULL, read_id TEXT, actual_digest TEXT,
    phase TEXT NOT NULL CHECK(
       (stage=0 AND phase='pending' AND read_id IS NULL AND actual_digest IS NULL)
       OR (stage>0 AND (phase='failed' OR (stage IN (1,3) AND phase='applied_unverified')
                                      OR (stage IN (2,4) AND phase='verified'))
           AND read_id IS NOT NULL AND length(read_id)=32 AND actual_digest IS NOT NULL AND length(actual_digest)=64)),
    pointer INTEGER GENERATED ALWAYS AS (CASE WHEN phase='failed' THEN NULL
        WHEN stage IN (1,2) THEN change_rev ELSE previous_rev END) STORED,
    CHECK(previous_rev IS NULL OR previous_rev<change_rev),
    CHECK(stage<3 OR previous_rev IS NOT NULL),
    PRIMARY KEY(owner_id,space_id,bot_id,change_rev,stage),
    UNIQUE(read_id),
    FOREIGN KEY(owner_id,space_id,bot_id,change_rev)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev),
    FOREIGN KEY(owner_id,space_id,bot_id,previous_rev)
        REFERENCES bot_binding_revision(owner_id,space_id,bot_id,binding_rev)
) STRICT;
CREATE TRIGGER bot_activation_fixed BEFORE UPDATE ON bot_activation BEGIN SELECT RAISE(ABORT,'fixed activation'); END;
CREATE TRIGGER bot_activation_keep BEFORE DELETE ON bot_activation BEGIN SELECT RAISE(ABORT,'keep activation'); END;

CREATE TRIGGER bot_enable_pending AFTER INSERT ON bot_binding_revision BEGIN
    INSERT INTO bot_activation
      SELECT o.owner_id,o.space_id,o.bot_id,NEW.binding_rev,0,
         CASE WHEN b.status='verified' THEN b.binding_rev END,o.accepted_ms,NULL,NULL,'pending'
      FROM bot_operation o LEFT JOIN bot_binding b USING(owner_id,space_id,bot_id) WHERE o.op_ref=NEW.op_ref;
END;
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
            AND NEW.checked_ms<live.expires_ms AND r.verdict='verified'
            AND NEW.actual_digest=target.config_digest AND r.actual_digest=target.config_digest))))
BEGIN SELECT RAISE(ABORT,'stale readback'); END;
CREATE TRIGGER bot_activation_apply AFTER INSERT ON bot_activation BEGIN
    INSERT INTO bot_binding
      SELECT NEW.owner_id,NEW.space_id,NEW.bot_id,NULL,NEW.change_rev,'pending',1,1
      WHERE NEW.stage=0 AND NOT EXISTS(SELECT 1 FROM bot_binding WHERE owner_id=NEW.owner_id
         AND space_id=NEW.space_id AND bot_id=NEW.bot_id);
    UPDATE bot_binding SET status='pending',change_rev=NEW.change_rev,binding_rev=NEW.pointer,
           control_epoch=control_epoch+1,grant_epoch=grant_epoch+1
      WHERE NEW.stage=0 AND owner_id=NEW.owner_id AND space_id=NEW.space_id AND bot_id=NEW.bot_id
         AND change_rev<>NEW.change_rev;
    UPDATE bot_binding SET status=NEW.phase,binding_rev=NEW.pointer
      WHERE NEW.stage>0 AND owner_id=NEW.owner_id AND space_id=NEW.space_id AND bot_id=NEW.bot_id
        AND change_rev=NEW.change_rev;
END;

-- Controls compare-and-advance exactly one layer. Archival also permanently
-- invalidates bound grants. Pausing an unverified activation discards its
-- pointer. Resume requires a completed verification of that exact pointer.
CREATE TABLE bot_control(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, bot_id TEXT NOT NULL, control_epoch INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('active','paused','archived','verified','revoked')),
    op_ref TEXT NOT NULL UNIQUE REFERENCES bot_operation(op_ref),
    PRIMARY KEY(owner_id,space_id,bot_id,control_epoch)
) STRICT;
CREATE TRIGGER bot_control_fixed BEFORE UPDATE ON bot_control BEGIN SELECT RAISE(ABORT,'fixed control'); END;
CREATE TRIGGER bot_control_keep BEFORE DELETE ON bot_control BEGIN SELECT RAISE(ABORT,'keep control'); END;
CREATE TRIGGER bot_control_admit BEFORE INSERT ON bot_control
WHEN NOT EXISTS(
    SELECT 1 FROM bot_operation o JOIN bot_profile p USING(owner_id,bot_id)
    LEFT JOIN bot_binding b USING(owner_id,space_id,bot_id)
    WHERE o.owner_id=NEW.owner_id AND o.space_id=NEW.space_id AND o.bot_id=NEW.bot_id
      AND o.controlled=NEW.op_ref AND o.target_id=o.bot_id AND o.expected_revision=NEW.control_epoch-1
      AND o.expected_revision=CASE WHEN o.space_id='' THEN p.control_epoch ELSE b.control_epoch END
      AND CASE o.action
        WHEN 'bot.pause' THEN p.status='active' AND NEW.status='paused'
        WHEN 'bot.resume' THEN p.status='paused' AND NEW.status='active'
        WHEN 'bot.archive' THEN p.status<>'archived' AND NEW.status='archived'
        WHEN 'bot.restore' THEN p.status='archived' AND NEW.status='active'
        WHEN 'bot.binding.pause' THEN b.status IN ('verified','pending','applied_unverified','failed') AND NEW.status='paused'
        WHEN 'bot.binding.revoke' THEN b.status<>'revoked' AND NEW.status='revoked'
        WHEN 'bot.binding.resume' THEN b.status='paused' AND NEW.status='verified' AND p.status<>'archived'
            AND EXISTS(SELECT 1 FROM bot_activation a WHERE a.owner_id=b.owner_id AND a.space_id=b.space_id
                AND a.bot_id=b.bot_id AND a.change_rev=b.change_rev AND a.phase='verified' AND a.pointer=b.binding_rev)
      END)
BEGIN SELECT RAISE(ABORT,'stale control'); END;
CREATE TRIGGER bot_control_apply AFTER INSERT ON bot_control BEGIN
    UPDATE bot_profile SET status=NEW.status,control_epoch=NEW.control_epoch
      WHERE NEW.space_id='' AND owner_id=NEW.owner_id AND bot_id=NEW.bot_id;
    UPDATE bot_binding SET status=NEW.status,control_epoch=NEW.control_epoch,
        binding_rev=CASE WHEN NEW.status='revoked' OR (NEW.status='paused' AND status<>'verified')
                         THEN NULL ELSE binding_rev END,
        grant_epoch=grant_epoch+(NEW.status='revoked')
      WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND bot_id=NEW.bot_id;
    UPDATE bot_binding SET status='revoked',binding_rev=NULL,control_epoch=control_epoch+1,grant_epoch=grant_epoch+1
      WHERE NEW.status='archived' AND owner_id=NEW.owner_id AND bot_id=NEW.bot_id AND status<>'revoked';
END;

-- Deny direct pointer writes even on a correctly versioned writer.
CREATE TRIGGER bot_profile_cas BEFORE UPDATE ON bot_profile
WHEN NEW.owner_id<>OLD.owner_id OR NEW.bot_id<>OLD.bot_id OR NEW.op_ref<>OLD.op_ref
 OR NOT (
    (NEW.label<>OLD.label AND NEW.display_rev=OLD.display_rev+1 AND NEW.status=OLD.status
      AND NEW.control_epoch=OLD.control_epoch AND NEW.head_version=OLD.head_version)
 OR (NEW.label=OLD.label AND NEW.display_rev=OLD.display_rev AND NEW.status=OLD.status
      AND NEW.control_epoch=OLD.control_epoch AND NEW.head_version=OLD.head_version+1
      AND EXISTS(SELECT 1 FROM bot_revision WHERE owner_id=OLD.owner_id AND bot_id=OLD.bot_id
         AND version=NEW.head_version))
 OR (NEW.label=OLD.label AND NEW.display_rev=OLD.display_rev AND NEW.head_version=OLD.head_version
      AND NEW.control_epoch=OLD.control_epoch+1 AND EXISTS(SELECT 1 FROM bot_control
        WHERE owner_id=OLD.owner_id AND space_id='' AND bot_id=OLD.bot_id
          AND control_epoch=NEW.control_epoch AND status=NEW.status)))
BEGIN SELECT RAISE(ABORT,'invalid profile transition'); END;
CREATE TRIGGER bot_binding_initial BEFORE INSERT ON bot_binding
WHEN NEW.status<>'pending' OR NEW.binding_rev IS NOT NULL OR NEW.control_epoch<>1 OR NEW.grant_epoch<>1
 OR NOT EXISTS(SELECT 1 FROM bot_activation WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
      AND bot_id=NEW.bot_id AND change_rev=NEW.change_rev AND stage=0)
BEGIN SELECT RAISE(ABORT,'invalid initial binding'); END;
CREATE TRIGGER bot_binding_cas BEFORE UPDATE ON bot_binding
WHEN NEW.owner_id<>OLD.owner_id OR NEW.space_id<>OLD.space_id OR NEW.bot_id<>OLD.bot_id
 OR NOT (
    (NEW.change_rev=OLD.change_rev+1 AND NEW.status='pending'
      AND NEW.binding_rev IS (CASE WHEN OLD.status='verified' THEN OLD.binding_rev END)
      AND NEW.control_epoch=OLD.control_epoch+1 AND NEW.grant_epoch=OLD.grant_epoch+1
      AND EXISTS(SELECT 1 FROM bot_activation WHERE owner_id=OLD.owner_id AND space_id=OLD.space_id
          AND bot_id=OLD.bot_id AND change_rev=NEW.change_rev AND stage=0))
 OR (NEW.change_rev=OLD.change_rev AND NEW.control_epoch=OLD.control_epoch AND NEW.grant_epoch=OLD.grant_epoch
      AND OLD.status IN ('pending','applied_unverified','failed')
      AND EXISTS(SELECT 1 FROM bot_activation WHERE owner_id=OLD.owner_id AND space_id=OLD.space_id
          AND bot_id=OLD.bot_id AND change_rev=OLD.change_rev AND phase=NEW.status AND pointer IS NEW.binding_rev
          AND stage=(SELECT max(a.stage) FROM bot_activation a WHERE a.owner_id=OLD.owner_id
              AND a.space_id=OLD.space_id AND a.bot_id=OLD.bot_id AND a.change_rev=OLD.change_rev)
          AND CASE OLD.status WHEN 'pending' THEN stage=1 WHEN 'failed' THEN stage=3
                   WHEN 'applied_unverified' THEN stage IN (2,4) END))
 OR (NEW.change_rev=OLD.change_rev AND NEW.control_epoch=OLD.control_epoch+1
      AND NEW.grant_epoch=OLD.grant_epoch+(NEW.status='revoked')
      AND NEW.binding_rev IS (CASE WHEN NEW.status='revoked' OR (NEW.status='paused' AND OLD.status<>'verified')
                                   THEN NULL ELSE OLD.binding_rev END)
      AND (EXISTS(SELECT 1 FROM bot_control WHERE owner_id=OLD.owner_id AND space_id=OLD.space_id
           AND bot_id=OLD.bot_id AND control_epoch=NEW.control_epoch AND status=NEW.status)
       OR (NEW.status='revoked' AND OLD.status<>'revoked' AND EXISTS(SELECT 1 FROM bot_profile
          WHERE owner_id=OLD.owner_id AND bot_id=OLD.bot_id AND status='archived')))))
BEGIN SELECT RAISE(ABORT,'invalid binding transition'); END;
