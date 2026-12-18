-- Studio's scene remains separate. This overlay stores only references and layout,
-- never asset bodies, tool grants, model credentials or a second task record.
CREATE TABLE projection_views (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, view_id INTEGER NOT NULL CHECK(view_id>0),
    library TEXT NOT NULL CHECK(length(library)=64),
    revision INTEGER NOT NULL CHECK(revision>0), layout INTEGER NOT NULL DEFAULT 1 CHECK(layout>0),
    writable INTEGER NOT NULL CHECK(writable IN (0,1)),
    closed INTEGER NOT NULL DEFAULT 0 CHECK(closed IN (0,1)),
    PRIMARY KEY(owner_id,space_id,view_id),
    UNIQUE(owner_id,library,view_id),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;

-- One proof binds the ordered selection, the optional destination and the ticket.
-- Bind and invalidate are terminal. A changed selection requires a new ticket.
CREATE TABLE projection_selections (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL, view_id INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)), proof TEXT NOT NULL CHECK(length(proof)=64),
    state TEXT NOT NULL DEFAULT 'preview' CHECK(state IN ('preview','consumed','invalid')),
    expires INTEGER NOT NULL,
    PRIMARY KEY(owner_id,task_id),
    FOREIGN KEY(owner_id,space_id,view_id) REFERENCES projection_views(owner_id,space_id,view_id)
) STRICT;
CREATE TRIGGER selection_terminal BEFORE UPDATE ON projection_selections
WHEN OLD.state<>'preview' OR NEW.state='preview' OR OLD.owner_id<>NEW.owner_id OR OLD.space_id<>NEW.space_id
  OR OLD.task_id<>NEW.task_id OR OLD.view_id<>NEW.view_id OR OLD.payload<>NEW.payload OR OLD.proof<>NEW.proof
  OR OLD.expires<>NEW.expires
BEGIN SELECT RAISE(ABORT,'immutable selection'); END;
CREATE TRIGGER selection_keep BEFORE DELETE ON projection_selections
WHEN OLD.state='consumed' BEGIN SELECT RAISE(ABORT,'keep input proof'); END;

-- A completed delivery adds one pending item per immutable version, in the
-- delivery transaction. Missing views never undo a valid task result.
CREATE TABLE projection_deliveries (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, view_id INTEGER NOT NULL, task_id TEXT NOT NULL,
    artifact TEXT NOT NULL, version INTEGER NOT NULL CHECK(version>0),
    revision INTEGER NOT NULL, layout INTEGER NOT NULL,
    receipt TEXT,
    PRIMARY KEY(owner_id,space_id,view_id,artifact,version),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES tasks(owner_id,space_id,task_id),
    FOREIGN KEY(owner_id,space_id,view_id) REFERENCES projection_views(owner_id,space_id,view_id)
) STRICT;
CREATE INDEX projection_pending ON projection_deliveries(owner_id,space_id,view_id,revision,layout)
WHERE receipt IS NULL;

-- Insertions and manual edits are serialized with the layout revision. Keep
-- receipts and removed identities so old retries cannot revive a removed card.
CREATE TABLE projection_nodes (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, view_id INTEGER NOT NULL,
    node TEXT NOT NULL, reference TEXT NOT NULL CHECK(json_valid(reference)),
    x REAL NOT NULL CHECK(abs(x)<=1000000), y REAL NOT NULL CHECK(abs(y)<=1000000),
    removed INTEGER NOT NULL DEFAULT 0 CHECK(removed IN (0,1)),
    PRIMARY KEY(owner_id,space_id,view_id,node),
    FOREIGN KEY(owner_id,space_id,view_id) REFERENCES projection_views(owner_id,space_id,view_id)
) STRICT;
CREATE UNIQUE INDEX projection_live ON projection_nodes(owner_id,space_id,view_id,reference)
WHERE removed=0;
CREATE TABLE projection_receipts (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, view_id INTEGER NOT NULL,
    operation TEXT NOT NULL, fingerprint TEXT NOT NULL, node TEXT NOT NULL,
    PRIMARY KEY(owner_id,space_id,view_id,operation),
    FOREIGN KEY(owner_id,space_id,view_id,node) REFERENCES projection_nodes(owner_id,space_id,view_id,node)
) STRICT;
