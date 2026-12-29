PRAGMA trusted_schema=OFF;
  PRAGMA busy_timeout=2000;
  CREATE TABLE IF NOT EXISTS directory(scope TEXT PRIMARY KEY, discover INTEGER NOT NULL) STRICT;
  CREATE TABLE IF NOT EXISTS package_drafts(scope TEXT,id TEXT,kind TEXT,slug TEXT,version TEXT,content TEXT,
    PRIMARY KEY(scope,id)) STRICT;
  CREATE TABLE IF NOT EXISTS board_links(scope TEXT,library TEXT,board INTEGER,revision INTEGER,layout TEXT,
    PRIMARY KEY(scope,library,board)) STRICT;
  CREATE TABLE IF NOT EXISTS roots(scope TEXT,source TEXT,path TEXT,identity TEXT,label TEXT,
    PRIMARY KEY(scope,source), UNIQUE(scope,identity)) STRICT;
  CREATE TABLE IF NOT EXISTS versions(scope TEXT,key TEXT,digest TEXT,PRIMARY KEY(scope,key)) STRICT;
  CREATE TABLE IF NOT EXISTS snapshots(scope TEXT,key TEXT,body TEXT,seal TEXT,PRIMARY KEY(scope,key)) STRICT;
  CREATE TABLE IF NOT EXISTS grants(scope TEXT,slot TEXT,key TEXT,source TEXT,kind TEXT,parent TEXT,
    digest TEXT,access TEXT,revision INTEGER,stale INTEGER,PRIMARY KEY(scope,slot)) STRICT;
  CREATE TABLE IF NOT EXISTS decisions(scope TEXT,revision INTEGER,at INTEGER,action TEXT,kind TEXT,
    key TEXT,digest TEXT,PRIMARY KEY(scope,revision)) STRICT;
  CREATE TRIGGER IF NOT EXISTS decisions_keep BEFORE DELETE ON decisions
    BEGIN SELECT RAISE(ABORT,'audit'); END;
  CREATE TRIGGER IF NOT EXISTS decisions_fixed BEFORE UPDATE ON decisions
    BEGIN SELECT RAISE(ABORT,'audit'); END;
  CREATE TRIGGER IF NOT EXISTS versions_fixed BEFORE UPDATE ON versions
    BEGIN SELECT RAISE(ABORT,'version'); END;
  CREATE TRIGGER IF NOT EXISTS snapshots_fixed BEFORE UPDATE ON snapshots
    BEGIN SELECT RAISE(ABORT,'snapshot'); END;
