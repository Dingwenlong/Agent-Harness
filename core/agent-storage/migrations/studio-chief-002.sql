-- Existing rows are writing runs. A code run creates one pending mode task,
-- never a legacy writing job, and can only link that task upon delivery.
ALTER TABLE chief_runs ADD COLUMN coding INTEGER NOT NULL DEFAULT 0
    CHECK(coding IN (0,1) AND (coding=0 OR (job IS NULL AND placed=0)));
ALTER TABLE chief_runs ADD COLUMN mode_task INTEGER REFERENCES mode_tasks(id)
    CHECK((mode_task IS NOT NULL)=(coding=1 AND state='delivered'));
CREATE UNIQUE INDEX one_code_delivery ON chief_runs(mode_task) WHERE mode_task IS NOT NULL;
UPDATE preferences SET v=2 WHERE k='chief_schema';
