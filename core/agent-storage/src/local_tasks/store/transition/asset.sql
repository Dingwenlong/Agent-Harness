a.series IS NOT NULL
AND a.mime IN ('text/plain','text/csv','text/markdown','application/json')
AND length(a.bytes) BETWEEN 1 AND ?4 AND a.bytes=CAST(a.body AS BLOB)
AND (a.origin IN ('sample','import','note') OR
  (a.origin='output'
   AND (SELECT count(*) FROM jobs WHERE output=a.id)+(SELECT count(*) FROM mode_tasks WHERE output=a.id)=1
   AND (EXISTS(SELECT 1 FROM jobs j LEFT JOIN jobs p ON p.id=j.dependency
          WHERE j.output=a.id AND j.state='accepted' AND (j.dependency IS NULL OR (p.state='accepted' AND p.board=j.board)))
        OR EXISTS(SELECT 1 FROM current_modes m LEFT JOIN current_modes p ON p.id=m.dependency
          WHERE m.output=a.id AND m.outcome='accepted' AND json_extract(m.evidence,'$.hash')=a.hash
          AND (m.dependency IS NULL OR (p.board=m.board AND p.outcome='accepted' AND p.revision=m.dependency_revision))))))
