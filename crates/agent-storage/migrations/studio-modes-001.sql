-- Studio only. v1 clients cannot enforce revocation and must refuse this database.
ALTER TABLE boards ADD COLUMN default_task_mode TEXT NOT NULL DEFAULT 'work'
    CHECK(default_task_mode IN ('work','coding'));

CREATE TABLE mode_tasks (
    id INTEGER PRIMARY KEY,
    operation TEXT NOT NULL UNIQUE,
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    preview_digest TEXT NOT NULL CHECK(length(preview_digest)=64),
    board INTEGER NOT NULL REFERENCES boards(id),
    board_revision INTEGER NOT NULL CHECK(board_revision>0),
    task_mode TEXT NOT NULL CHECK(task_mode IN ('work','coding')),
    action TEXT NOT NULL CHECK((task_mode='work' AND action='report')
        OR (task_mode='coding' AND action IN ('review','patch','verified_patch'))),
    title TEXT NOT NULL,
    -- Exact inputs and evidence are immutable. Neither holds raw source text.
    manifest TEXT NOT NULL CHECK(json_type(manifest)='object'),
    evidence TEXT NOT NULL CHECK(json_type(evidence)='object'),
    output INTEGER NOT NULL UNIQUE REFERENCES assets(id),
    dependency INTEGER,
    dependency_revision INTEGER,
    CHECK((dependency IS NULL)=(dependency_revision IS NULL)),
    CHECK(dependency IS NULL OR dependency<id),
    UNIQUE(id,board),
    FOREIGN KEY(dependency,board) REFERENCES mode_tasks(id,board)
) STRICT;
CREATE INDEX mode_dependents ON mode_tasks(dependency);

-- Revisions are append-only, including invalidation of downstream decisions.
CREATE TABLE mode_decisions (
    task INTEGER NOT NULL REFERENCES mode_tasks(id),
    revision INTEGER NOT NULL CHECK(revision>0),
    outcome TEXT NOT NULL CHECK(outcome IN ('pending','partial','blocked','accepted','rejected','revoked','stale')),
    created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER)),
    PRIMARY KEY(task,revision)
) STRICT;
CREATE TRIGGER mode_binding_pinned BEFORE UPDATE ON mode_tasks
BEGIN SELECT RAISE(ABORT,'immutable mode task'); END;
CREATE TRIGGER mode_decision_pinned BEFORE UPDATE ON mode_decisions
BEGIN SELECT RAISE(ABORT,'immutable mode decision'); END;
CREATE TRIGGER mode_history_pinned BEFORE DELETE ON mode_decisions
BEGIN SELECT RAISE(ABORT,'immutable mode history'); END;
CREATE VIEW current_modes AS
SELECT t.*,d.revision,d.outcome FROM mode_tasks t
JOIN mode_decisions d ON d.task=t.id
WHERE d.revision=(SELECT max(revision) FROM mode_decisions WHERE task=t.id);

INSERT INTO preferences(k,v) VALUES ('mode_schema',1);
PRAGMA user_version=2;
