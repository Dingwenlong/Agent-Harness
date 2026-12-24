PRAGMA user_version=1;
CREATE TABLE app_writer_state(
 user_key TEXT NOT NULL,
 config_id TEXT NOT NULL,
 writer_epoch TEXT NOT NULL CHECK(length(writer_epoch)=32),
 clean_shutdown INTEGER NOT NULL CHECK(clean_shutdown IN (0,1)),
 PRIMARY KEY(user_key,config_id)
) STRICT;
CREATE TABLE locale_settings(
 user_key TEXT NOT NULL,
 config_id TEXT NOT NULL,
 ui_locale TEXT NOT NULL CHECK(ui_locale IN ('zh-CN','en','zh-TW')),
 revision INTEGER NOT NULL CHECK(revision>=1),
 legacy_state TEXT NOT NULL CHECK(legacy_state IN ('imported','absent','invalid')),
 PRIMARY KEY(user_key,config_id),
 FOREIGN KEY(user_key,config_id) REFERENCES app_writer_state(user_key,config_id)
) STRICT;
CREATE TABLE app_clients(
 user_key TEXT NOT NULL,
 config_id TEXT NOT NULL,
 registration_id TEXT NOT NULL CHECK(length(registration_id)=32),
 client_id TEXT NOT NULL,
 public_key TEXT NOT NULL,
 capabilities TEXT NOT NULL CHECK(capabilities='settings.locale.get,settings.locale.set,settings.locale.changed,operation.get,client.revoke'),
 auth_epoch INTEGER NOT NULL CHECK(auth_epoch>=1),
 valid_until INTEGER NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('active','frozen','revoked')),
 PRIMARY KEY(user_key,config_id,registration_id),
 UNIQUE(user_key,config_id,client_id,public_key),
 FOREIGN KEY(user_key,config_id) REFERENCES app_writer_state(user_key,config_id)
) STRICT;
CREATE UNIQUE INDEX current_app_client ON app_clients(user_key,config_id,client_id)
 WHERE state IN ('active','frozen');
CREATE TABLE locale_receipts(
 user_key TEXT NOT NULL,
 config_id TEXT NOT NULL,
 registration_id TEXT NOT NULL,
 action TEXT NOT NULL CHECK(action='settings.locale.set'),
 op_key TEXT NOT NULL CHECK(length(op_key)=32),
 op_ref TEXT NOT NULL UNIQUE CHECK(length(op_ref)=32),
 request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
 expected_revision INTEGER NOT NULL CHECK(expected_revision>=1),
 requested_locale TEXT NOT NULL CHECK(requested_locale IN ('zh-CN','en','zh-TW')),
 status TEXT NOT NULL CHECK(status IN ('committed','conflict')),
 result_revision INTEGER NOT NULL CHECK(result_revision>=1),
 result_locale TEXT NOT NULL CHECK(result_locale IN ('zh-CN','en','zh-TW')),
 committed_at INTEGER NOT NULL,
 PRIMARY KEY(user_key,config_id,registration_id,action,op_key),
 FOREIGN KEY(user_key,config_id,registration_id) REFERENCES app_clients(user_key,config_id,registration_id)
) STRICT;
