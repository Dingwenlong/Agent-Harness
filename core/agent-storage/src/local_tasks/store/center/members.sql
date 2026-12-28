-- The rows to enrich have already passed the B1 source and visibility checks.
-- Join the immutable assignment to its original execution, never to a name or
-- the latest run of another attempt. The current binding controls visibility,
-- not the version that performed the work. Upgrades preserve attribution, but
-- a later project revocation or profile archival ends that period of service.
SELECT a.space_id,a.task_id,a.session_id,a.bot_id,p.label,
       json_array(a.assignment_id,a.request_digest,a.run_id,a.version,a.binding_rev,
           a.profile_epoch,a.binding_epoch,a.project_epoch,a.grant_epoch,
           p.display_rev,p.control_epoch,b.change_rev,b.control_epoch,
           g.gate_revision,g.writer_generation,
           (SELECT max(c.generation) FROM assignment_claim c
            WHERE c.owner_id=a.owner_id AND c.space_id=a.space_id
              AND c.assignment_id=a.assignment_id)),a.kind
  FROM assignment a
  JOIN assignment_origin z USING(owner_id,space_id,task_id,session_id,assignment_id)
  JOIN visible_sessions s USING(owner_id,space_id,session_id)
  JOIN dispatch_gates g USING(owner_id,space_id,task_id,run_id,kind)
  JOIN bot_binding_revision v ON v.owner_id=a.owner_id AND v.space_id=a.space_id
       AND v.bot_id=a.bot_id AND v.binding_rev=a.binding_rev AND v.version=a.version
  JOIN bot_binding b ON b.owner_id=a.owner_id AND b.space_id=a.space_id AND b.bot_id=a.bot_id
  JOIN bot_profile p USING(owner_id,bot_id)
 WHERE a.owner_id=?1 AND (?2 IS NULL OR a.space_id=?2)
   AND s.archived=0
   AND (a.kind='bot_model' OR (a.kind='local' AND EXISTS(
       SELECT 1 FROM task_runs r JOIN task_operations o USING(owner_id,space_id,task_id)
       WHERE r.owner_id=a.owner_id AND r.space_id=a.space_id AND r.task_id=a.task_id
         AND r.session_id=a.session_id AND r.execution_id=a.run_id AND r.attempt=1
         AND o.kind='b2.assignment.v1' AND o.operation_key=a.task_id AND o.fingerprint=a.request_digest)))
   AND p.status IN ('active','paused') AND b.status IN ('verified','paused') AND b.binding_rev IS NOT NULL
   AND NOT EXISTS(SELECT 1 FROM bot_control c
       WHERE c.owner_id=a.owner_id AND c.space_id=a.space_id AND c.bot_id=a.bot_id
         AND c.control_epoch>a.binding_epoch AND c.status='revoked')
   AND NOT EXISTS(SELECT 1 FROM bot_control c
       WHERE c.owner_id=a.owner_id AND c.space_id='' AND c.bot_id=a.bot_id
         AND c.control_epoch>a.profile_epoch AND c.status='archived')
 ORDER BY a.space_id,a.task_id
