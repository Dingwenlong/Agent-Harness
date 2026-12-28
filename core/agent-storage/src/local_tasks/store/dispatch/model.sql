-- Shared by the negotiated center and the original C2 reader. Keep current
-- network permission out of this relation: losing it cannot erase a receipt.
WITH visible AS MATERIALIZED (
    SELECT * FROM bot_model_status
    WHERE owner_id=?1 AND (?2 IS NULL OR space_id=?2) AND (?3 IS NULL OR task_id=?3)
)
SELECT s.space_id,s.task_id,s.session_id,s.run_id,s.state,s.outcome,s.revision,
       a.bot_id,a.assignment_id,a.binding_rev,a.version,
       s.status,s.held,t.goal,t.created_at_ms,json_extract(a.route,'$.meter') AS meter,
       json_array(a.assignment_id,a.request_digest,a.version,a.binding_rev,a.profile_epoch,
            a.binding_epoch,a.project_epoch,a.grant_epoch,c.generation,c.until_ms,
            s.gate_revision,s.held,i.status,i.request_digest,t.result_ref,
            json_extract(t.budget_json,'$.attempts.'||s.task_id||'.usage'),
            (SELECT json_group_array(json_array(r.round,r.state,r.usage) ORDER BY r.round)
             FROM api_rounds r WHERE r.owner_id=s.owner_id AND r.space_id=s.space_id AND r.task_id=s.task_id),
            (SELECT json_group_array(json_array(j.execution_id,j.state) ORDER BY j.execution_id)
             FROM tool_journal j WHERE j.owner_id=s.owner_id AND j.space_id=s.space_id AND j.task_id=s.task_id))
            AS seal,
       (SELECT count(*) FROM api_rounds r WHERE r.owner_id=s.owner_id AND r.space_id=s.space_id
           AND r.task_id=s.task_id AND r.state IN ('answer','tool')) AS settled,
       EXISTS(SELECT 1 FROM api_rounds r WHERE r.owner_id=s.owner_id AND r.space_id=s.space_id
            AND r.task_id=s.task_id AND r.state='claimed')
       OR EXISTS(SELECT 1 FROM tool_journal j WHERE j.owner_id=s.owner_id AND j.space_id=s.space_id
            AND j.task_id=s.task_id AND j.state='dispatched') AS busy,
       -- A released gate cannot revive an earlier claim. This hint is
       -- never authority to dispatch: C2 validates the whole live relation.
       s.gate_revision=c.gate_revision AND c.until_ms>CAST(unixepoch('subsec')*1000 AS INTEGER)
         AND EXISTS(SELECT 1 FROM model_access k WHERE k.owner_id=s.owner_id AND k.space_id=s.space_id
           AND k.session_id=s.session_id AND k.permit=json_extract(a.route,'$.permit')) AS live
FROM visible s
JOIN assignment a USING(owner_id,space_id,task_id,session_id,run_id,assignment_id)
JOIN assignment_origin z USING(owner_id,space_id,task_id,session_id,assignment_id)
JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev,version)
JOIN bot_operation o USING(owner_id,space_id,op_ref)
JOIN tasks t USING(owner_id,space_id,task_id,session_id)
JOIN personal_text p USING(owner_id,space_id,task_id,session_id)
JOIN personal_inference i USING(owner_id,space_id,task_id)
JOIN messages m USING(owner_id,space_id,session_id,message_id)
JOIN assignment_claim c USING(owner_id,space_id,assignment_id)
WHERE c.generation=(SELECT max(k.generation) FROM assignment_claim k WHERE k.owner_id=s.owner_id
      AND k.space_id=s.space_id AND k.assignment_id=s.assignment_id)
  AND o.action='assignment.request' AND o.target_id=a.intent_id AND o.request_digest=a.request_digest
  AND p.intent_id=s.task_id AND p.operation_key=s.task_id AND p.policy_revision=1
  AND m.revision=1 AND m.role='human' AND m.plan_json IS NULL AND t.goal=json_extract(m.body_json,'$.text')
  AND length(CAST(t.goal AS BLOB)) BETWEEN 1 AND 16384
  AND i.request_digest=json_extract(t.budget_json,'$.request_digest')
  AND ((s.status='running' AND s.state='running' AND s.outcome='pending')
    OR (s.status='completed' AND ((s.state='needs_review' AND s.outcome='pending')
        OR (s.state='completed' AND s.outcome IN ('accepted','rejected'))))
    OR (s.status IN ('failed','interrupted') AND s.state='failed')
    OR (s.status='stopped' AND s.state='cancelled'))
