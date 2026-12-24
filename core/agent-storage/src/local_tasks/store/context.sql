-- A project grants each executor independently. Revision 1 is the offline
-- tools-only default. Historical snapshots do not confer current authority.
CREATE TABLE task_profiles (
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>=2), policy TEXT NOT NULL CHECK(json_valid(policy)),
    PRIMARY KEY(owner_id,space_id,revision),
    FOREIGN KEY(owner_id,space_id) REFERENCES spaces(owner_id,space_id)
) STRICT;
CREATE TRIGGER task_profile_frozen BEFORE UPDATE ON task_profiles BEGIN SELECT RAISE(ABORT,'immutable profile'); END;
CREATE TRIGGER task_profile_keep BEFORE DELETE ON task_profiles BEGIN SELECT RAISE(ABORT,'immutable profile'); END;

CREATE TABLE execution_routes (
    execution_id TEXT PRIMARY KEY REFERENCES task_runs(execution_id),
    rules TEXT NOT NULL CHECK(json_valid(rules)), route TEXT NOT NULL CHECK(json_valid(route)),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64)
) STRICT;
CREATE TRIGGER route_frozen BEFORE UPDATE ON execution_routes BEGIN SELECT RAISE(ABORT,'immutable route'); END;
CREATE TRIGGER route_keep BEFORE DELETE ON execution_routes BEGIN SELECT RAISE(ABORT,'immutable route'); END;

-- A dependency can only consume a verified digest. The root is the sole budget owner.
CREATE TABLE task_units (
    execution_id TEXT NOT NULL REFERENCES execution_routes(execution_id),
    ordinal INTEGER NOT NULL CHECK(ordinal>=1),
    mode TEXT NOT NULL CHECK(mode IN ('work','coding')),
    unit TEXT NOT NULL, dependency INTEGER, max_calls INTEGER NOT NULL CHECK(max_calls BETWEEN 0 AND 3),
    used INTEGER NOT NULL DEFAULT 0 CHECK(used BETWEEN 0 AND max_calls),
    state TEXT NOT NULL CHECK(state IN ('queued','running','completed','failed','blocked','cancelled')),
    input_hash TEXT, output_hash TEXT, evidence TEXT,
    CHECK(dependency IS NULL OR dependency<ordinal),
    PRIMARY KEY(execution_id,ordinal),
    FOREIGN KEY(execution_id,dependency) REFERENCES task_units(execution_id,ordinal)
) STRICT;
