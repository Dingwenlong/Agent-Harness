-- Separate from the private review ledger. Only an accepted run may create a desktop job.
CREATE TABLE chief_runs (
    operation TEXT PRIMARY KEY, fingerprint TEXT NOT NULL,
    board INTEGER NOT NULL REFERENCES boards(id),
    task TEXT NOT NULL CHECK(json_valid(task)),
    state TEXT NOT NULL CHECK(state IN ('running','stopping','cancelled','failed','rejected','delivered','interrupted')),
    summary TEXT NOT NULL CHECK(json_valid(summary)),
    job INTEGER UNIQUE REFERENCES jobs(id),
    placed INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER))
) STRICT;
CREATE UNIQUE INDEX one_active_chief ON chief_runs((1)) WHERE state IN ('running','stopping');
INSERT INTO preferences(k,v) VALUES ('chief_schema',1);
