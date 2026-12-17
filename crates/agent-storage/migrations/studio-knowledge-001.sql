-- Additive extension. Original desktop clients can keep reading the base schema.
CREATE TABLE knowledge_atoms (
    id INTEGER PRIMARY KEY,
    board INTEGER NOT NULL REFERENCES boards(id),
    name TEXT NOT NULL,
    name_key TEXT NOT NULL,
    version INTEGER NOT NULL CHECK(version>0),
    previous INTEGER REFERENCES knowledge_atoms(id),
    kind TEXT NOT NULL CHECK(kind IN ('term','metric','rule','process','faq','action','capability')),
    aliases TEXT NOT NULL CHECK(json_type(aliases)='array'),
    body TEXT NOT NULL,
    source INTEGER NOT NULL REFERENCES assets(id),
    quote TEXT NOT NULL,
    requires INTEGER REFERENCES knowledge_atoms(id),
    state TEXT NOT NULL CHECK(state IN ('candidate','active','rejected','superseded','retired')),
    created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER)),
    reviewed INTEGER,
    UNIQUE (board,name_key,version)
) STRICT;
CREATE UNIQUE INDEX knowledge_current ON knowledge_atoms(board,name_key,state)
    WHERE state IN ('candidate','active');
CREATE TRIGGER knowledge_immutable BEFORE UPDATE OF id,board,name,name_key,version,previous,kind,aliases,
    body,source,quote,requires,created ON knowledge_atoms
BEGIN SELECT RAISE(ABORT,'immutable knowledge revision'); END;

-- Every row pins exactly one approved revision, even after replacement.
CREATE TABLE job_knowledge (
    job INTEGER NOT NULL REFERENCES jobs(id),
    atom INTEGER NOT NULL REFERENCES knowledge_atoms(id),
    ordinal INTEGER NOT NULL,
    PRIMARY KEY(job,atom), UNIQUE(job,ordinal)
) STRICT;
CREATE INDEX knowledge_usage ON job_knowledge(atom);

CREATE VIEW knowledge_status AS
SELECT k.*,
    NOT EXISTS(SELECT 1 FROM assets newer WHERE newer.series=s.series AND newer.version>s.version)
    AND (k.state!='candidate' OR k.previous IS NULL OR EXISTS(
        SELECT 1 FROM knowledge_atoms prior WHERE prior.id=k.previous AND prior.state='active'
    ))
    AND (k.requires IS NULL OR EXISTS(
        SELECT 1 FROM knowledge_atoms p JOIN assets src ON src.id=p.source
        WHERE p.id=k.requires AND p.state='active' AND p.board=k.board AND p.requires IS NULL
        AND NOT EXISTS(SELECT 1 FROM assets newer WHERE newer.series=src.series AND newer.version>src.version)
    )) AS fresh
FROM knowledge_atoms k JOIN assets s ON s.id=k.source;
INSERT INTO preferences(k,v) VALUES ('knowledge_schema',1);
