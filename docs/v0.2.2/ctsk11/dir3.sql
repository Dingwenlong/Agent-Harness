-- Independent DIR2 -> DIR3 transaction. Verify the exact DIR2 fingerprint first.
-- No adoption of old grants by CTSK. The host binds one locked file and one tag.
CREATE TABLE dir3_instance(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    instance TEXT NOT NULL CHECK(length(instance)=64 AND instance NOT GLOB '*[^0-9a-f]*'),
    binding TEXT NOT NULL CHECK(length(binding)=64 AND binding NOT GLOB '*[^0-9a-f]*'),
    identity TEXT NOT NULL CHECK(length(identity)>0)
) STRICT;

CREATE TABLE dir3_receipt(
    scope TEXT NOT NULL CHECK(length(scope)=64),
    seq INTEGER NOT NULL CHECK(seq>0),
    operation TEXT NOT NULL CHECK(length(operation)=32),
    request_digest TEXT NOT NULL CHECK(length(request_digest)=64),
    previous TEXT NOT NULL CHECK(length(previous)=64),
    result TEXT NOT NULL CHECK(length(result)=64),
    PRIMARY KEY(scope,seq), UNIQUE(scope,operation)
) STRICT;
CREATE TRIGGER dir3_append BEFORE INSERT ON dir3_receipt
WHEN NOT EXISTS(SELECT 1 FROM dir3_instance)
 OR NEW.seq <> (SELECT coalesce(max(seq),0)+1 FROM dir3_receipt WHERE scope=NEW.scope)
 OR (NEW.seq>1 AND NEW.previous IS NOT
     (SELECT result FROM dir3_receipt WHERE scope=NEW.scope AND seq=NEW.seq-1))
BEGIN SELECT RAISE(ABORT,'directory sequence'); END;

-- Remains quarantined until Studio's original delete can be verified.
CREATE TABLE dir3_quarantine(
    scope TEXT NOT NULL, library TEXT NOT NULL, board INTEGER NOT NULL,
    revision INTEGER NOT NULL, operation TEXT NOT NULL,
    PRIMARY KEY(scope,library,board), UNIQUE(scope,operation)
) STRICT;
CREATE VIEW dir3_layout AS SELECT b.* FROM board_links b WHERE NOT EXISTS(
    SELECT 1 FROM dir3_quarantine q WHERE q.scope=b.scope AND q.library=b.library AND q.board=b.board);
CREATE TRIGGER dir3_layout_hold BEFORE INSERT ON board_links WHEN EXISTS(
    SELECT 1 FROM dir3_quarantine q WHERE q.scope=NEW.scope AND q.library=NEW.library AND q.board=NEW.board)
BEGIN SELECT RAISE(ABORT,'board pending'); END;
CREATE TRIGGER dir3_layout_frozen BEFORE UPDATE ON board_links WHEN EXISTS(
    SELECT 1 FROM dir3_quarantine q WHERE (q.scope,q.library,q.board) IN
        ((NEW.scope,NEW.library,NEW.board),(OLD.scope,OLD.library,OLD.board)))
BEGIN SELECT RAISE(ABORT,'board pending'); END;
CREATE TRIGGER dir3_instance_UPDATE BEFORE UPDATE ON dir3_instance
BEGIN SELECT RAISE(ABORT,'fixed directory record'); END;
CREATE TRIGGER dir3_instance_DELETE BEFORE DELETE ON dir3_instance
BEGIN SELECT RAISE(ABORT,'fixed directory record'); END;
CREATE TRIGGER dir3_receipt_UPDATE BEFORE UPDATE ON dir3_receipt
BEGIN SELECT RAISE(ABORT,'fixed directory record'); END;
CREATE TRIGGER dir3_receipt_DELETE BEFORE DELETE ON dir3_receipt
BEGIN SELECT RAISE(ABORT,'fixed directory record'); END;

-- Statically complete even for non-grant DML and pre-migration prepared statements.
CREATE TRIGGER writer3_directory_INSERT BEFORE INSERT ON directory
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_directory_UPDATE BEFORE UPDATE ON directory
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_directory_DELETE BEFORE DELETE ON directory
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_package_drafts_INSERT BEFORE INSERT ON package_drafts
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_package_drafts_UPDATE BEFORE UPDATE ON package_drafts
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_package_drafts_DELETE BEFORE DELETE ON package_drafts
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_board_links_INSERT BEFORE INSERT ON board_links
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_board_links_UPDATE BEFORE UPDATE ON board_links
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_board_links_DELETE BEFORE DELETE ON board_links
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_roots_INSERT BEFORE INSERT ON roots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_roots_UPDATE BEFORE UPDATE ON roots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_roots_DELETE BEFORE DELETE ON roots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_versions_INSERT BEFORE INSERT ON versions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_versions_UPDATE BEFORE UPDATE ON versions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_versions_DELETE BEFORE DELETE ON versions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_snapshots_INSERT BEFORE INSERT ON snapshots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_snapshots_UPDATE BEFORE UPDATE ON snapshots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_snapshots_DELETE BEFORE DELETE ON snapshots
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_grants_INSERT BEFORE INSERT ON grants
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_grants_UPDATE BEFORE UPDATE ON grants
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_grants_DELETE BEFORE DELETE ON grants
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_decisions_INSERT BEFORE INSERT ON decisions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_decisions_UPDATE BEFORE UPDATE ON decisions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_decisions_DELETE BEFORE DELETE ON decisions
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_instance_INSERT BEFORE INSERT ON dir3_instance
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_instance_UPDATE BEFORE UPDATE ON dir3_instance
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_instance_DELETE BEFORE DELETE ON dir3_instance
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_receipt_INSERT BEFORE INSERT ON dir3_receipt
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_receipt_UPDATE BEFORE UPDATE ON dir3_receipt
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_receipt_DELETE BEFORE DELETE ON dir3_receipt
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_quarantine_INSERT BEFORE INSERT ON dir3_quarantine
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_quarantine_UPDATE BEFORE UPDATE ON dir3_quarantine
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;
CREATE TRIGGER writer3_dir3_quarantine_DELETE BEFORE DELETE ON dir3_quarantine
WHEN dir3_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete directory writer'); END;

PRAGMA application_id=0x44495233;
PRAGMA user_version=3;
