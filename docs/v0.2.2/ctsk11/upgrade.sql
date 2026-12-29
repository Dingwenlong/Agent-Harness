-- Within the exclusive offline transaction, verified CTSK 10 only.
-- Source definitions: ../ctsk10/{identity,assignment}.sql and
-- ../../v0.2.1/ctsk9/candidate.sql. No IF EXISTS, no legacy files edited.
-- Install directory.sql, assignment.sql, history.sql, learning.sql in order.
-- Then generate writer11_ for each ordinary table, verify, publish version last.
-- Consumers kept intact: dispatch_open and bot_claimable both depend on
-- bot_dispatch_eligible. history_scope and history_bind consume history_frozen.
DROP VIEW bot_dispatch_eligible;
DROP TRIGGER assignment_admit;
DROP TRIGGER bot_readback;
DROP TRIGGER bot_enable;
DROP TRIGGER bot_trial_admit;
DROP VIEW bot_trial_current;
DROP TRIGGER history_segment;
DROP VIEW history_frozen;
DROP VIEW history_eligible;
