-- The rows to enrich have already passed the B1 source and visibility checks.
-- Join the immutable assignment to its original execution, never to a name or
-- the latest run of another attempt. A revocation or rebind cannot revive it.
SELECT a.space_id,a.task_id,a.session_id,a.bot_id,p.label,
       json_array(a.assignment_id,a.request_digest,a.run_id,a.version,a.binding_rev,
           a.profile_epoch,a.binding_epoch,a.project_epoch,a.grant_epoch,
           p.display_rev,p.control_epoch,b.change_rev,b.control_epoch,
           g.gate_revision,g.writer_generation,
           (SELECT max(c.generation) FROM assignment_claim c
            WHERE c.owner_id=a.owner_id AND c.space_id=a.space_id
              AND c.assignment_id=a.assignment_id))
  FROM assignment a
  JOIN assignment_origin z USING(owner_id,space_id,task_id,session_id,assignment_id)
  JOIN visible_sessions s USING(owner_id,space_id,session_id)
  JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
  JOIN dispatch_gates g USING(owner_id,space_id,task_id,run_id,kind)
  JOIN task_operations o USING(owner_id,space_id,task_id)
  JOIN bot_binding_revision v ON v.owner_id=a.owner_id AND v.space_id=a.space_id
       AND v.bot_id=a.bot_id AND v.binding_rev=a.binding_rev AND v.version=a.version
  JOIN bot_binding b USING(owner_id,space_id,bot_id,binding_rev,grant_epoch)
  JOIN bot_profile p USING(owner_id,bot_id)
 WHERE a.owner_id=?1 AND (?2 IS NULL OR a.space_id=?2)
   AND s.archived=0 AND a.kind='local' AND r.execution_id=a.run_id AND r.attempt=1
   AND o.kind='b2.assignment.v1' AND o.operation_key=a.task_id AND o.fingerprint=a.request_digest
   AND p.status IN ('active','paused') AND b.status IN ('verified','paused')
 ORDER BY a.space_id,a.task_id
