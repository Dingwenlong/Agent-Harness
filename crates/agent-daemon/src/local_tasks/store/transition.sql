-- CTSK 4. An import is a reference and a receipt, never a second task, approval
-- or copy of the bytes. An existing source version cannot silently change.
CREATE TABLE source_imports(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('project','studio')),
    library TEXT NOT NULL CHECK(length(library)=64),
    kind TEXT NOT NULL, object_id TEXT NOT NULL, version INTEGER NOT NULL CHECK(version>0),
    hash TEXT NOT NULL CHECK(length(hash)=64), receipt TEXT NOT NULL UNIQUE CHECK(length(receipt)=64),
    PRIMARY KEY(owner_id,space_id,source,library,kind,object_id,version),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;
CREATE TRIGGER source_import_keep BEFORE DELETE ON source_imports
BEGIN SELECT RAISE(ABORT,'keep import receipt'); END;
CREATE TRIGGER source_import_frozen BEFORE UPDATE ON source_imports
BEGIN SELECT RAISE(ABORT,'immutable import receipt'); END;

-- Each project has a monotonically increasing dispatch generation. A stopped
-- project can still finish, inspect and reconcile work already in flight.
CREATE TABLE submission_gates(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK(generation>0),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    PRIMARY KEY(owner_id,space_id), FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;
INSERT INTO submission_gates SELECT owner_id,space_id,1,1 FROM spaces;
CREATE TRIGGER init_dispatch_gate AFTER INSERT ON spaces
BEGIN INSERT INTO submission_gates VALUES(NEW.owner_id,NEW.space_id,1,1); END;

-- For upgraded project databases both owners of the protocol use the SAME
-- physical row. Studio work remains on its original ledger. A transfer is
-- one-way and durable even if the application exits between the two commits.
CREATE TABLE task_writers(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    writer TEXT NOT NULL CHECK(writer IN ('legacy','frozen','core')),
    generation INTEGER NOT NULL CHECK(generation>0),
    receipt TEXT CHECK(length(receipt)=64),
    PRIMARY KEY(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
INSERT INTO task_writers
    SELECT owner_id,space_id,task_id,'legacy',1,NULL FROM tasks WHERE parent_task_id IS NULL;
CREATE TRIGGER retain_task_writer BEFORE DELETE ON task_writers
BEGIN SELECT RAISE(ABORT,'keep writer'); END;
CREATE TRIGGER change_task_writer BEFORE UPDATE ON task_writers
WHEN NEW.owner_id!=OLD.owner_id OR NEW.space_id!=OLD.space_id OR NEW.task_id!=OLD.task_id
    OR NEW.generation!=OLD.generation+1 OR NEW.receipt IS NULL
    OR NOT ((OLD.writer='legacy' AND NEW.writer='frozen') OR (OLD.writer='frozen' AND NEW.writer='core'))
BEGIN SELECT RAISE(ABORT,'invalid handoff'); END;
CREATE TRIGGER init_task_writer AFTER INSERT ON tasks WHEN NEW.parent_task_id IS NULL
BEGIN INSERT INTO task_writers VALUES(NEW.owner_id,NEW.space_id,NEW.task_id,'core',1,NULL); END;

-- An old approval did not cover a v4 execution route. Only transfer roots
-- with no outstanding effects. Both barriers, cancellation and fresh review
-- state commit with the upgrade. Do not modify a budget or an old receipt.
CREATE TEMP TABLE waiting_v3 AS
SELECT t.owner_id,t.space_id,t.task_id,r.execution_id FROM tasks t
JOIN task_runs r USING(owner_id,space_id,task_id)
JOIN tool_journal j ON j.execution_id=r.execution_id
JOIN approvals a ON a.execution_id=r.execution_id
WHERE t.parent_task_id IS NULL AND t.state='queued' AND t.outcome='pending'
  AND r.attempt=t.acceptance_revision AND j.state IN ('planned','pending_approval')
  AND a.state!='consumed'
  AND NOT EXISTS(SELECT 1 FROM execution_routes e WHERE e.execution_id=r.execution_id)
  AND NOT EXISTS(SELECT 1 FROM unsettled_roots u WHERE u.owner_id=t.owner_id AND u.space_id=t.space_id AND u.task_id=t.task_id)
  AND NOT EXISTS(SELECT 1 FROM tasks c WHERE c.owner_id=t.owner_id AND c.root_space_id=t.space_id AND c.root_task_id=t.task_id
      AND c.parent_task_id IS NOT NULL AND c.state NOT IN ('completed','failed','cancelled'));
UPDATE task_writers SET writer='frozen',generation=2,receipt=lower(hex(randomblob(32)))
WHERE (owner_id,space_id,task_id) IN (SELECT owner_id,space_id,task_id FROM waiting_v3);
UPDATE approvals SET state='invalidated' WHERE state IN ('pending','approved')
  AND execution_id IN (SELECT execution_id FROM waiting_v3);
UPDATE tool_journal SET state='cancelled' WHERE execution_id IN (SELECT execution_id FROM waiting_v3);
UPDATE tasks SET state='waiting_approval',revision=revision+1,
    grant_json=json_set(grant_json,'$.reason','任务升级后需重新授权')
WHERE (owner_id,space_id,task_id) IN (SELECT owner_id,space_id,task_id FROM waiting_v3);
UPDATE task_writers SET writer='core',generation=3,receipt=lower(hex(randomblob(32)))
WHERE (owner_id,space_id,task_id) IN (SELECT owner_id,space_id,task_id FROM waiting_v3);
DROP TABLE temp.waiting_v3;

CREATE TRIGGER gate_new_task BEFORE INSERT ON tasks
WHEN (NEW.parent_task_id IS NULL AND json_extract(NEW.grant_json,'$.writer_protocol') IS NOT 4)
    OR NOT EXISTS(SELECT 1 FROM submission_gates
        WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND enabled=1)
    OR (NEW.parent_task_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM task_writers
        WHERE owner_id=NEW.owner_id AND space_id=NEW.root_space_id AND task_id=NEW.root_task_id AND writer!='frozen'))
BEGIN SELECT RAISE(ABORT,'new submissions stopped'); END;

-- Enforce at the ledger boundary too. A stale window cannot dispatch a held
-- operation, but terminal receipts from the old writer can still arrive.
CREATE VIEW allowed_dispatches AS
    SELECT t.owner_id,t.space_id,t.task_id FROM tasks t
    JOIN task_writers w ON w.owner_id=t.owner_id AND w.space_id=t.root_space_id AND w.task_id=t.root_task_id
    JOIN submission_gates g ON g.owner_id=t.owner_id AND g.space_id=t.space_id
    WHERE g.enabled=1 AND w.writer!='frozen';
CREATE TRIGGER gate_new_step BEFORE INSERT ON tool_journal
WHEN NOT EXISTS(SELECT 1 FROM allowed_dispatches
    WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'unavailable writer'); END;
CREATE TRIGGER gate_claim BEFORE UPDATE OF state ON tool_journal
WHEN NEW.state='dispatched' AND NOT EXISTS(SELECT 1 FROM allowed_dispatches
    WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'unavailable writer'); END;
CREATE TRIGGER gate_rework BEFORE UPDATE OF acceptance_revision ON tasks
WHEN NEW.acceptance_revision!=OLD.acceptance_revision AND NOT EXISTS(SELECT 1 FROM allowed_dispatches
    WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'unavailable writer'); END;
