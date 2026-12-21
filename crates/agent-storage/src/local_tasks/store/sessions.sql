-- CTSK v1 has exactly one session per project. The old key is retained.
DROP INDEX local_session;
CREATE TABLE session_heads (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    first_session INTEGER NOT NULL CHECK(first_session IN (0,1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    generation INTEGER NOT NULL DEFAULT 1 CHECK(generation>0),
    touched INTEGER NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '',
    draft TEXT NOT NULL DEFAULT '{"goal":"","model":"auto","kind":"","sources":[]}' CHECK(json_valid(draft)),
    last_write TEXT,
    PRIMARY KEY(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id)
) STRICT;
CREATE UNIQUE INDEX session_first ON session_heads(owner_id,space_id) WHERE first_session=1;
CREATE INDEX session_page ON session_heads(owner_id,space_id,archived,touched);
CREATE TRIGGER session_first_fixed BEFORE UPDATE OF owner_id,space_id,session_id,first_session ON session_heads
BEGIN SELECT RAISE(ABORT,'immutable session binding'); END;
CREATE TRIGGER session_first_keep BEFORE DELETE ON session_heads WHEN OLD.first_session=1
BEGIN SELECT RAISE(ABORT,'immutable first session'); END;

INSERT INTO session_heads(owner_id,space_id,session_id,first_session,touched)
SELECT owner_id,space_id,session_id,1,row_number() OVER (ORDER BY created_at_ms,space_id) FROM sessions;

CREATE TRIGGER session_new AFTER INSERT ON sessions BEGIN
    INSERT INTO session_heads(owner_id,space_id,session_id,first_session,touched)
    VALUES(NEW.owner_id,NEW.space_id,NEW.session_id,
        NOT EXISTS(SELECT 1 FROM session_heads WHERE owner_id=NEW.owner_id AND space_id=NEW.space_id),
        (SELECT coalesce(max(touched),0)+1 FROM session_heads));
END;

-- Archival only hides a conversation. The original task ledger stays readable.
CREATE VIEW visible_sessions AS
SELECT h.* FROM session_heads h JOIN local_spaces s USING(owner_id,space_id,session_id)
WHERE EXISTS(SELECT 1 FROM session_heads f JOIN local_spaces p USING(owner_id,space_id,session_id)
    WHERE f.owner_id=h.owner_id AND f.space_id=h.space_id AND f.first_session=1);

-- History and file search use the same project visibility gate as session reads.
CREATE VIEW visible_entries AS
SELECT e.* FROM local_entries e JOIN tasks t USING(owner_id,space_id,task_id)
JOIN visible_sessions h ON h.owner_id=t.owner_id AND h.space_id=t.space_id AND h.session_id=t.session_id
WHERE json_extract(e.draft,'$.session')=t.session_id;

CREATE TABLE session_files (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    hash TEXT NOT NULL, body TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,session_id,hash),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES session_heads(owner_id,space_id,session_id)
) STRICT;

-- A turn is identified by its session and position, separately from any task.
CREATE TABLE session_turns (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position>0), version INTEGER NOT NULL CHECK(version>0),
    goal TEXT NOT NULL, response TEXT NOT NULL, refs TEXT NOT NULL CHECK(json_valid(refs)),
    task_id TEXT,
    PRIMARY KEY(owner_id,space_id,session_id,position,version),
    UNIQUE(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,session_id) REFERENCES session_heads(owner_id,space_id,session_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id)
) STRICT;
PRAGMA user_version=2;
