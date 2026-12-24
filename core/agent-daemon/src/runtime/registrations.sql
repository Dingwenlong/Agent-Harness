PRAGMA user_version=1;
CREATE TABLE workspace_state(
 user_key TEXT NOT NULL, workspace_id TEXT NOT NULL, owner_id TEXT NOT NULL,
 instance_epoch TEXT NOT NULL, clean_shutdown INTEGER NOT NULL CHECK(clean_shutdown IN (0,1)),
 PRIMARY KEY(user_key,workspace_id,owner_id)
) STRICT;
CREATE UNIQUE INDEX one_workspace ON workspace_state((1));
CREATE TABLE registrations(
 user_key TEXT NOT NULL, workspace_id TEXT NOT NULL, owner_id TEXT NOT NULL,
 registration_id TEXT NOT NULL UNIQUE, client_id TEXT NOT NULL, public_key TEXT NOT NULL,
 scopes TEXT NOT NULL CHECK(scopes='[]'),
 capabilities TEXT NOT NULL CHECK(capabilities='session.describe,client.revoke'),
 auth_epoch INTEGER NOT NULL CHECK(auth_epoch>=1), valid_until INTEGER NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('active','frozen','revoked')),
 PRIMARY KEY(user_key,workspace_id,owner_id,registration_id),
 UNIQUE(user_key,workspace_id,owner_id,client_id,public_key),
 FOREIGN KEY(user_key,workspace_id,owner_id) REFERENCES workspace_state
) STRICT;
CREATE UNIQUE INDEX one_current ON registrations(user_key,workspace_id,owner_id,client_id)
 WHERE state IN ('active','frozen');
CREATE TRIGGER revoked_terminal BEFORE UPDATE ON registrations
 WHEN OLD.state='revoked' OR NEW.auth_epoch<>OLD.auth_epoch+1
 BEGIN SELECT RAISE(ABORT,'invalid grant transition'); END;
CREATE TRIGGER registration_keep BEFORE DELETE ON registrations
 BEGIN SELECT RAISE(ABORT,'retain registration'); END;
