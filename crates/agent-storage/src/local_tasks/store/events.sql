-- CTSK 7. Keep the SSE/outbox rules intact. A project is born with an empty
-- local stream. Imported CTPA spaces have a different owner and no stream.
CREATE TABLE console_heads(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    stream TEXT NOT NULL UNIQUE CHECK(length(stream)=32),
    head INTEGER NOT NULL DEFAULT 0 CHECK(head>=0),
    trimmed_through INTEGER NOT NULL DEFAULT 0 CHECK(trimmed_through BETWEEN 0 AND head),
    auth_epoch INTEGER NOT NULL DEFAULT 1 CHECK(auth_epoch>0),
    PRIMARY KEY(owner_id,space_id),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;
CREATE TABLE console_changes(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, seq INTEGER NOT NULL CHECK(seq>0),
    task_id TEXT, class TEXT NOT NULL CHECK(class IN ('progress','attention','terminal','reset')),
    PRIMARY KEY(owner_id,space_id,seq),
    FOREIGN KEY(owner_id,space_id) REFERENCES console_heads(owner_id,space_id)
) STRICT, WITHOUT ROWID;
INSERT INTO console_heads(owner_id,space_id,stream)
    SELECT owner_id,space_id,lower(hex(randomblob(16))) FROM spaces
    WHERE owner_id=(SELECT owner_id FROM personal_home);
CREATE TRIGGER console_project AFTER INSERT ON spaces
WHEN NEW.owner_id=(SELECT owner_id FROM personal_home)
BEGIN
    INSERT INTO console_heads(owner_id,space_id,stream)
    VALUES(NEW.owner_id,NEW.space_id,lower(hex(randomblob(16))));
END;
