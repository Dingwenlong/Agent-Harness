-- Rebuild the only two CTSK 9 tables affected by the new run kind.
-- Executed in the caller's IMMEDIATE transaction with foreign keys ON.
-- No stage infers a gate or a Bot identity from an existing task.
CREATE TABLE next_dispatch_gates(
 owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
 run_id TEXT NOT NULL UNIQUE CHECK(length(run_id)=64),
 kind TEXT NOT NULL CHECK(kind IN ('local','loop','bot_model')),
 gate_revision INTEGER NOT NULL CHECK(gate_revision>0),
 held INTEGER NOT NULL CHECK(held IN (0,1)),
 writer_generation INTEGER NOT NULL CHECK(writer_generation>0),
 PRIMARY KEY(owner_id,space_id,task_id),
 FOREIGN KEY(owner_id,space_id,task_id) REFERENCES task_writers(owner_id,space_id,task_id)
) STRICT;
CREATE TABLE next_dispatch_receipts(
 owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
 operation TEXT NOT NULL CHECK(operation IN ('hold','release')),
 operation_id TEXT NOT NULL CHECK(length(operation_id)=32),
 fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
 run_id TEXT NOT NULL CHECK(length(run_id)=64),
 task_revision INTEGER NOT NULL CHECK(task_revision>0),
 gate_revision INTEGER NOT NULL CHECK(gate_revision>1),
 PRIMARY KEY(owner_id,operation,operation_id),
 UNIQUE(owner_id,space_id,task_id,gate_revision),
 FOREIGN KEY(owner_id,space_id,task_id) REFERENCES next_dispatch_gates(owner_id,space_id,task_id)
) STRICT;
INSERT INTO next_dispatch_gates(rowid,owner_id,space_id,task_id,run_id,kind,gate_revision,held,writer_generation)
 SELECT rowid,owner_id,space_id,task_id,run_id,kind,gate_revision,held,writer_generation FROM dispatch_gates;
INSERT INTO next_dispatch_receipts(rowid,owner_id,space_id,task_id,operation,operation_id,fingerprint,run_id,task_revision,gate_revision)
 SELECT rowid,owner_id,space_id,task_id,operation,operation_id,fingerprint,run_id,task_revision,gate_revision FROM dispatch_receipts;

-- Drop only the external dependencies. Table-owned triggers drop with their tables.
DROP TRIGGER dispatch_child;
DROP TRIGGER dispatch_journal;
DROP TRIGGER dispatch_claim;
DROP TRIGGER dispatch_unit;
DROP TRIGGER dispatch_rework;
DROP TRIGGER dispatch_api;
DROP VIEW dispatch_blocked;
DROP VIEW dispatch_open;
DROP TABLE dispatch_receipts;
DROP TABLE dispatch_gates;
-- Avoid ALTER TABLE reparsing history_live in Python. It uses scalar
-- functions for which Python cannot declare SQLITE_INNOCUOUS. Keep
-- trusted_schema OFF and reconstruct the verified parent before its child.
CREATE TABLE dispatch_gates(
 owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
 run_id TEXT NOT NULL UNIQUE CHECK(length(run_id)=64),
 kind TEXT NOT NULL CHECK(kind IN ('local','loop','bot_model')),
 gate_revision INTEGER NOT NULL CHECK(gate_revision>0),
 held INTEGER NOT NULL CHECK(held IN (0,1)),
 writer_generation INTEGER NOT NULL CHECK(writer_generation>0),
 PRIMARY KEY(owner_id,space_id,task_id),
 FOREIGN KEY(owner_id,space_id,task_id) REFERENCES task_writers(owner_id,space_id,task_id)
) STRICT;
CREATE TABLE dispatch_receipts(
 owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
 operation TEXT NOT NULL CHECK(operation IN ('hold','release')),
 operation_id TEXT NOT NULL CHECK(length(operation_id)=32),
 fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
 run_id TEXT NOT NULL CHECK(length(run_id)=64),
 task_revision INTEGER NOT NULL CHECK(task_revision>0),
 gate_revision INTEGER NOT NULL CHECK(gate_revision>1),
 PRIMARY KEY(owner_id,operation,operation_id),
 UNIQUE(owner_id,space_id,task_id,gate_revision),
 FOREIGN KEY(owner_id,space_id,task_id) REFERENCES dispatch_gates(owner_id,space_id,task_id)
) STRICT;
INSERT INTO dispatch_gates(rowid,owner_id,space_id,task_id,run_id,kind,gate_revision,held,writer_generation)
 SELECT rowid,owner_id,space_id,task_id,run_id,kind,gate_revision,held,writer_generation FROM next_dispatch_gates;
INSERT INTO dispatch_receipts(rowid,owner_id,space_id,task_id,operation,operation_id,fingerprint,run_id,task_revision,gate_revision)
 SELECT rowid,owner_id,space_id,task_id,operation,operation_id,fingerprint,run_id,task_revision,gate_revision FROM next_dispatch_receipts;
DROP TABLE next_dispatch_receipts;
DROP TABLE next_dispatch_gates;

-- The membership predicate is defined in assignment.sql, before the first
-- post-migration read. Legacy loop and local runs retain their old checks.
CREATE VIEW dispatch_open AS
 SELECT g.owner_id,g.space_id,g.task_id,g.run_id FROM dispatch_gates g
 JOIN tasks t USING(owner_id,space_id,task_id)
 JOIN task_writers w USING(owner_id,space_id,task_id)
 JOIN submission_gates p USING(owner_id,space_id)
 WHERE g.held=0 AND w.writer='core' AND w.generation=g.writer_generation AND p.enabled=1
 AND t.parent_task_id IS NULL AND t.outcome='pending' AND t.state IN ('running','queued')
 AND json_extract(t.grant_json,'$.hold') IS NULL
 AND (g.kind='loop' OR g.kind='bot_model' OR EXISTS(SELECT 1 FROM task_runs r
      WHERE r.execution_id=g.run_id AND r.task_id=t.task_id AND r.space_id=t.space_id
        AND r.owner_id=t.owner_id AND r.attempt=t.acceptance_revision))
 AND ((g.kind IN ('local','loop') AND NOT EXISTS(
        SELECT 1 FROM assignment_origin a WHERE a.owner_id=g.owner_id
         AND a.space_id=g.space_id AND a.task_id=g.task_id))
   OR EXISTS(SELECT 1 FROM bot_dispatch_eligible a WHERE a.owner_id=g.owner_id
         AND a.space_id=g.space_id AND a.task_id=g.task_id AND a.run_id=g.run_id AND a.kind=g.kind));
CREATE VIEW dispatch_blocked AS
 SELECT t.owner_id,t.space_id,t.task_id FROM tasks t JOIN dispatch_gates g
 ON g.owner_id=t.owner_id AND g.space_id=t.root_space_id AND g.task_id=t.root_task_id
 WHERE NOT EXISTS(SELECT 1 FROM dispatch_open o WHERE o.run_id=g.run_id)
 UNION ALL
 SELECT t.owner_id,t.space_id,t.task_id FROM tasks t JOIN assignment_origin a
 ON a.owner_id=t.owner_id AND a.space_id=t.root_space_id AND a.task_id=t.root_task_id
 WHERE NOT EXISTS(SELECT 1 FROM dispatch_gates g WHERE g.owner_id=a.owner_id
   AND g.space_id=a.space_id AND g.task_id=a.task_id);

-- Reinstall the reviewed CTSK 8/9 triggers verbatim, including old writer fences.
CREATE TRIGGER dispatch_keep BEFORE DELETE ON dispatch_gates
BEGIN SELECT RAISE(ABORT,'keep dispatch gate'); END;
CREATE TRIGGER dispatch_immutable BEFORE UPDATE ON dispatch_gates
WHEN NEW.owner_id!=OLD.owner_id OR NEW.space_id!=OLD.space_id OR NEW.task_id!=OLD.task_id
 OR NEW.kind!=OLD.kind OR NEW.gate_revision!=OLD.gate_revision+1
 OR NEW.writer_generation!=OLD.writer_generation
 OR (NEW.run_id=OLD.run_id AND NEW.held=OLD.held)
 OR (NEW.run_id!=OLD.run_id AND (OLD.kind!='local' OR OLD.held!=NEW.held))
BEGIN SELECT RAISE(ABORT,'invalid dispatch transition'); END;
CREATE TRIGGER dispatch_receipt_keep BEFORE DELETE ON dispatch_receipts
BEGIN SELECT RAISE(ABORT,'keep dispatch decision'); END;
CREATE TRIGGER dispatch_receipt_frozen BEFORE UPDATE ON dispatch_receipts
BEGIN SELECT RAISE(ABORT,'immutable dispatch decision'); END;
CREATE TRIGGER dispatch_child BEFORE INSERT ON tasks
WHEN NEW.parent_task_id IS NOT NULL AND EXISTS(SELECT 1 FROM dispatch_blocked
 WHERE owner_id=NEW.owner_id AND space_id=NEW.root_space_id AND task_id=NEW.root_task_id)
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER dispatch_journal BEFORE INSERT ON tool_journal
WHEN NOT (NEW.tool_version='project_local_v3' AND NEW.state='pending_approval'
 AND EXISTS(SELECT 1 FROM dispatch_gates g WHERE g.owner_id=NEW.owner_id AND g.space_id=NEW.space_id
 AND g.task_id=NEW.task_id AND g.kind='local' AND (g.held=0 OR EXISTS(
 SELECT 1 FROM tasks t WHERE t.owner_id=g.owner_id AND t.space_id=g.space_id AND t.task_id=g.task_id
 AND t.state='queued' AND t.acceptance_revision=NEW.step AND NOT EXISTS(
 SELECT 1 FROM task_runs r WHERE r.execution_id=g.run_id AND r.attempt=t.acceptance_revision)))))
 AND NOT (NEW.tool_version='project_loop_v1' AND NEW.tool_name IN ('stop','finish') AND NEW.state='completed')
 AND EXISTS(SELECT 1 FROM dispatch_blocked
 WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER dispatch_claim BEFORE UPDATE OF state ON tool_journal
WHEN NEW.state='dispatched' AND EXISTS(SELECT 1 FROM dispatch_blocked
 WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER dispatch_unit BEFORE UPDATE OF state ON task_units
WHEN NEW.state='running' AND EXISTS(SELECT 1 FROM task_runs r JOIN dispatch_gates g
 USING(owner_id,space_id,task_id) WHERE r.execution_id=NEW.execution_id
 AND NOT EXISTS(SELECT 1 FROM dispatch_open WHERE run_id=NEW.execution_id))
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER dispatch_rework BEFORE UPDATE OF acceptance_revision ON tasks
WHEN OLD.acceptance_revision<>NEW.acceptance_revision AND OLD.state NOT IN ('completed','failed') AND EXISTS(SELECT 1 FROM dispatch_gates
 WHERE owner_id=OLD.owner_id AND space_id=OLD.root_space_id AND task_id=OLD.root_task_id AND held=1)
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER console_dispatch AFTER UPDATE ON dispatch_gates
BEGIN
 UPDATE console_heads SET head=head+1,trimmed_through=max(trimmed_through,head+1-10000)
 WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id;
 SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'missing console head') END;
 INSERT INTO console_changes SELECT owner_id,space_id,head,NEW.task_id,'attention'
 FROM console_heads WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id;
 DELETE FROM console_changes WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id
 AND seq<=(SELECT trimmed_through FROM console_heads WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id);
END;
CREATE TRIGGER writer8_dispatch_gates_INSERT BEFORE INSERT ON dispatch_gates
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer8_dispatch_gates_UPDATE BEFORE UPDATE ON dispatch_gates
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer8_dispatch_gates_DELETE BEFORE DELETE ON dispatch_gates
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer8_dispatch_receipts_INSERT BEFORE INSERT ON dispatch_receipts
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer8_dispatch_receipts_UPDATE BEFORE UPDATE ON dispatch_receipts
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer8_dispatch_receipts_DELETE BEFORE DELETE ON dispatch_receipts
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER dispatch_api BEFORE INSERT ON api_rounds
WHEN EXISTS(SELECT 1 FROM dispatch_blocked
 WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id AND task_id=NEW.task_id)
BEGIN SELECT RAISE(ABORT,'dispatch closed'); END;
CREATE TRIGGER writer9_dispatch_gates_INSERT BEFORE INSERT ON dispatch_gates
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer9_dispatch_gates_UPDATE BEFORE UPDATE ON dispatch_gates
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer9_dispatch_gates_DELETE BEFORE DELETE ON dispatch_gates
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer9_dispatch_receipts_INSERT BEFORE INSERT ON dispatch_receipts
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer9_dispatch_receipts_UPDATE BEFORE UPDATE ON dispatch_receipts
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
CREATE TRIGGER writer9_dispatch_receipts_DELETE BEFORE DELETE ON dispatch_receipts
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;
