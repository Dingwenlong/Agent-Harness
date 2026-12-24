-- Scope is the local user's shared shelf or the stable id of one project.
-- Board-era atoms and job citations stay intact, with no implied promotion.
CREATE TABLE IF NOT EXISTS library_atoms (
  id INTEGER PRIMARY KEY,
  scope TEXT NOT NULL,
  name TEXT NOT NULL,
  name_key TEXT NOT NULL,
  version INTEGER NOT NULL CHECK(version>0),
  previous INTEGER REFERENCES library_atoms(id),
  kind TEXT NOT NULL,
  aliases TEXT NOT NULL CHECK(json_type(aliases)='array'),
  body TEXT NOT NULL,
  source INTEGER NOT NULL REFERENCES assets(id),
  quote TEXT NOT NULL,
  location TEXT NOT NULL,
  generator TEXT NOT NULL CHECK(generator IN ('manual','local')),
  state TEXT NOT NULL CHECK(state IN ('candidate','active','rejected','retired','superseded')),
  created INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec')*1000 AS INTEGER)),
  reviewed INTEGER,
  UNIQUE(scope,name_key,version)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS library_current ON library_atoms(scope,name_key,state)
  WHERE state IN ('candidate','active');
CREATE INDEX IF NOT EXISTS library_source ON library_atoms(source);
CREATE TRIGGER IF NOT EXISTS library_immutable BEFORE UPDATE OF
  id,scope,name,name_key,version,previous,kind,aliases,body,source,quote,location,generator,created
  ON library_atoms BEGIN SELECT RAISE(ABORT,'immutable knowledge version'); END;
CREATE TRIGGER IF NOT EXISTS library_history BEFORE DELETE ON library_atoms
  BEGIN SELECT RAISE(ABORT,'preserve knowledge history'); END;
-- Historical follow-up briefs also depend on the approval of the original
-- report or inspection. Recompute eligibility for staging, review and use.
CREATE VIEW IF NOT EXISTS library_sources AS
 SELECT s.*, NOT EXISTS (SELECT 1 FROM assets n WHERE n.series=s.series AND n.version>s.version)
 AND (s.origin!='output' OR EXISTS (
   SELECT 1 FROM jobs j LEFT JOIN chief_runs c ON c.job=j.id
   WHERE j.output=s.id AND j.state='accepted' AND (
     c.operation IS NULL OR c.operation NOT GLOB 'wp2-*' OR
     EXISTS (SELECT 1 FROM current_modes m WHERE m.board=j.board AND m.outcome='accepted'
       AND m.action='report' AND m.task_mode='work' AND m.dependency IS NULL
       AND c.operation='wp2-r'||m.id||'-b'||m.board||'-o'||m.output) OR
     EXISTS (SELECT 1 FROM jobs p WHERE p.board=j.board AND p.state='accepted'
       AND p.kind='inspect' AND p.dependency IS NULL
       AND c.operation='wp2-i'||p.id||'-b'||p.board||'-o'||p.output)
   )
 )) AS eligible FROM assets s;
CREATE VIEW IF NOT EXISTS library_status AS
 SELECT k.*,s.name AS filename,s.version AS source_version,s.series AS series,s.hash AS source_hash,
   s.eligible
   AND (k.state!='candidate' OR k.previous IS NULL OR EXISTS(
     SELECT 1 FROM library_atoms p WHERE p.id=k.previous AND p.scope=k.scope AND p.state='active'
   )) AS fresh
 FROM library_atoms k JOIN library_sources s ON s.id=k.source;
