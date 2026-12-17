-- Local workspace DB only. Never applied to the v2.3 review database.
CREATE TABLE assets (
    id INTEGER PRIMARY KEY, series INTEGER, version INTEGER NOT NULL CHECK(version>0),
    name TEXT NOT NULL, mime TEXT NOT NULL, hash TEXT NOT NULL CHECK(length(hash)=64),
    bytes BLOB NOT NULL, body TEXT, favorite INTEGER NOT NULL DEFAULT 0,
    origin TEXT NOT NULL CHECK(origin IN ('sample','import','note','output')),
    created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER)),
    FOREIGN KEY(series) REFERENCES assets(id), UNIQUE(series,version)
) STRICT;
CREATE TRIGGER pinned_version BEFORE UPDATE OF version,name,mime,hash,bytes,body,origin,created ON assets
BEGIN SELECT RAISE(ABORT,'immutable asset'); END;
CREATE TABLE boards (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
    scene TEXT NOT NULL CHECK(json_valid(scene))
) STRICT;
CREATE TABLE jobs (
    id INTEGER PRIMARY KEY, operation TEXT UNIQUE NOT NULL, fingerprint TEXT NOT NULL,
    board INTEGER NOT NULL REFERENCES boards(id), board_revision INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('brief','poster','inspect','todo')),
    title TEXT NOT NULL, inputs TEXT NOT NULL CHECK(json_valid(inputs)),
    output INTEGER REFERENCES assets(id), dependency INTEGER REFERENCES jobs(id),
    state TEXT NOT NULL CHECK(state IN ('pending','accepted','rejected')),
    created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER))
) STRICT;
CREATE TABLE preferences(k TEXT PRIMARY KEY,v INTEGER NOT NULL) STRICT;
INSERT INTO preferences VALUES ('inspect',1);
PRAGMA application_id=1213354804;
PRAGMA user_version=1;
