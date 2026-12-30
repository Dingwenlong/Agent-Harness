-- Unfiltered by project in the global view. Group by the complete local key
-- even where older clients generated globally unique IDs.
WITH local_steps AS (
    SELECT r.execution_id,count(*) AS total,sum(u.state='completed') AS done,
           max(u.ordinal) FILTER (WHERE u.state NOT IN ('queued','blocked')) AS latest
      FROM task_runs r JOIN tasks t USING(owner_id,space_id,task_id,session_id)
      JOIN task_units u USING(execution_id)
     WHERE r.owner_id=?1 AND (?2 IS NULL OR r.space_id=?2) AND r.attempt=t.acceptance_revision
       AND json_extract(t.grant_json,'$.plan_ref') IS NULL
     GROUP BY r.execution_id
), model_steps AS (
    SELECT j.owner_id,j.space_id,j.task_id,j.state,
           sum(j.tool_name<>'model' AND j.state='completed') AS done,
           max(2*j.step+(j.tool_name<>'model')) AS latest
      FROM tool_journal j JOIN tasks t USING(owner_id,space_id,task_id,session_id)
     WHERE j.owner_id=?1 AND (?2 IS NULL OR j.space_id=?2)
       AND j.privacy_mode='local_only' AND j.scope_json=t.scope_json
       AND json_extract(t.grant_json,'$.plan_ref') IS NOT NULL
       AND j.parent_execution_id IS NULL AND j.tool_version IN ('project_loop_v1','project_loop_call_v1')
       AND json_extract(j.request_json,'$.binding')=t.submit_hash
     GROUP BY j.owner_id,j.space_id,j.task_id
), candidates AS (
    SELECT d.owner_id,d.space_id,d.task_id,
           json_group_array(json_array(d.deliverable_id,d.version,d.sha256,d.state,a.candidate_digest)
                            ORDER BY d.deliverable_id,d.version) AS seal
      FROM deliverables d JOIN tasks t USING(owner_id,space_id,task_id)
      LEFT JOIN artifact_outputs a USING(owner_id,space_id,task_id,deliverable_id,version)
     WHERE d.owner_id=?1 AND (?2 IS NULL OR d.space_id=?2)
       AND coalesce(a.attempt,d.version)=t.acceptance_revision
     GROUP BY d.owner_id,d.space_id,d.task_id
), unsettled AS (
    SELECT t.owner_id,t.root_space_id AS space_id,t.root_task_id AS task_id,
           count(*) AS effects,max(j.execution_id) AS execution_id,max(j.state) AS state
      FROM tasks t JOIN tool_journal j USING(owner_id,space_id,task_id)
     WHERE t.owner_id=?1 AND (?2 IS NULL OR t.root_space_id=?2)
       AND (j.state IN ('dispatched','suspended','needs_review','partial')
            OR (j.parent_execution_id IS NOT NULL AND j.state IN ('planned','pending_approval')))
     GROUP BY t.owner_id,t.root_space_id,t.root_task_id
)
SELECT p.summary,p.session_id,json_extract(p.grant_json,'$.plan_ref') AS plan_ref,
       p.submit_hash,coalesce(l.done,m.done,0),l.total,
       json_array(t.evaluation_revision,r.execution_id,p.submit_hash,c.seal,x.proof,
                  l.done,l.total,l.latest,u.state,m.done,m.latest,m.state,g.gate_revision),
       g.held AS dispatch_held,
       CASE WHEN g.held=1 THEN EXISTS(SELECT 1 FROM task_units b
          WHERE b.execution_id=g.run_id AND b.state='running') ELSE 0 END AS dispatch_busy,
       CASE WHEN p.state='running' AND z.effects=1 AND z.state='dispatched'
          AND z.execution_id=r.execution_id THEN r.execution_id END,
       CASE WHEN p.state='queued' THEN a.expires_at_ms END,
       CASE WHEN p.outcome='inconclusive' THEN EXISTS(SELECT 1 FROM feedback_events f
          WHERE f.owner_id=p.owner_id AND f.space_id=p.space_id AND f.task_id=p.task_id
          AND f.event_type='task.review.retract'
          AND json_extract(f.payload_json,'$.acceptance_revision')=p.acceptance_revision) ELSE 0 END,
       EXISTS(SELECT 1 FROM messages m WHERE m.owner_id=p.owner_id AND m.operation_id='plan:'||p.task_id),
       -- This is a display hint, never proof of authority to resume. A NULL
       -- execution means an ordinary task, not an interrupted R1 checklist.
       CASE WHEN p.state IN ('queued','running') AND r.attempt=1 AND op.operation_key IS NOT NULL
           THEN r.execution_id END,
       -- Only the R1 branch consumes this takeover probe. Skip the correlated
       -- check entirely for ordinary and member tasks in the same project.
       CASE WHEN op.operation_key IS NOT NULL AND p.state IN ('queued','running')
           AND p.outcome='pending' AND r.attempt=1 AND l.total=1
           AND t.evaluation_revision=0 AND t.evaluation_json IS NULL AND t.result_ref IS NULL AND t.evidence_json='[]'
           AND g.run_id=r.execution_id AND g.kind='local' AND p.submit_hash=r.request_hash
           AND a.request_hash=r.request_hash AND a.actor_id=t.owner_id AND a.space_id=p.space_id
           AND a.owner_id=p.owner_id AND json_type(t.budget_json,'$.network')='false'
           AND json_type(p.grant_json,'$.plan_ref') IS NULL AND json_type(t.budget_json,'$.team') IS NULL
           AND json_extract(t.budget_json,'$.model_spent')=0 AND json_extract(t.budget_json,'$.max_model_attempts')=0
           AND json_extract(t.budget_json,'$.limit')>=1 THEN EXISTS (
           SELECT 1 FROM execution_routes e JOIN task_units k USING(execution_id)
           JOIN tool_journal j USING(execution_id) JOIN task_writers w USING(owner_id,space_id,task_id)
           JOIN submission_gates sg USING(owner_id,space_id) JOIN session_heads sh USING(owner_id,space_id,session_id)
           JOIN messages i USING(owner_id,space_id,session_id)
           WHERE e.execution_id=r.execution_id AND w.writer='core' AND w.generation=g.writer_generation
             AND j.owner_id=p.owner_id AND j.space_id=p.space_id AND j.task_id=p.task_id AND j.session_id=p.session_id
             AND sg.enabled=1 AND sh.archived=0 AND j.request_hash=r.request_hash
             AND j.tool_version='project_local_v3' AND j.tool_name='checklist' AND j.idempotency_key=r.execution_id
             AND j.parent_execution_id IS NULL AND j.result_ref IS NULL AND j.result_hash IS NULL AND j.result_json IS NULL
             AND k.mode='work' AND k.unit='checklist' AND k.ordinal=1 AND k.state='queued' AND k.dependency IS NULL
             AND k.used=0 AND k.max_calls=0 AND k.input_hash IS NULL AND k.output_hash IS NULL AND k.evidence IS NULL
             AND i.message_id=r.input_ref AND i.deleted_at_ms IS NULL AND i.role='human' AND i.scope_json=t.scope_json
             AND i.turn_id=p.task_id AND i.privacy_mode='local_only' AND i.revision=1
             AND coalesce(json_extract(i.body_json,'$.policy'),1)=coalesce((
                SELECT max(fp.revision) FROM task_profiles fp WHERE fp.owner_id=p.owner_id AND fp.space_id=p.space_id),1)
             AND length(json_extract(e.rules,'$.r1_context_digest'))=64
             AND ((t.state='queued' AND a.state='approved' AND a.consumed_at_ms IS NULL
                    AND j.state='pending_approval' AND json_extract(t.budget_json,'$.spent')=0
                    AND json_extract(t.budget_json,'$.attempts')='{}')
                  OR (t.state='running' AND a.state='consumed' AND a.consumed_at_ms IS NOT NULL
                    AND j.state='dispatched' AND json_extract(t.budget_json,'$.spent')=1
                    AND json_extract(t.budget_json,'$.attempts')=json_object('1',r.execution_id)))
             AND NOT EXISTS (SELECT 1 FROM source_imports si WHERE si.owner_id=p.owner_id
                  AND si.space_id=p.space_id AND si.source='studio')
             AND NOT EXISTS (SELECT 1 FROM tool_journal x WHERE x.owner_id=p.owner_id AND x.space_id=p.space_id
                  AND x.task_id=p.task_id AND x.execution_id<>r.execution_id)
             AND NOT EXISTS (SELECT 1 FROM tasks x WHERE x.owner_id=p.owner_id AND x.root_space_id=p.space_id
                  AND x.root_task_id=p.task_id AND x.parent_task_id IS NOT NULL)
       ) ELSE 0 END
FROM project_status p JOIN tasks t USING(owner_id,space_id,task_id)
LEFT JOIN dispatch_gates g USING(owner_id,space_id,task_id)
LEFT JOIN task_runs r ON r.owner_id=p.owner_id AND r.space_id=p.space_id AND r.task_id=p.task_id
    AND r.session_id=p.session_id AND r.attempt=p.acceptance_revision
LEFT JOIN approvals a ON a.execution_id=r.execution_id
LEFT JOIN task_operations op ON op.owner_id=p.owner_id AND op.operation_key=p.task_id
    AND op.space_id=p.space_id AND op.task_id=p.task_id AND op.kind='r1.submit.v1'
    AND op.revision=1 AND length(op.fingerprint)=64 AND op.fingerprint NOT GLOB '*[^0-9a-f]*'
LEFT JOIN projection_selections x USING(owner_id,space_id,task_id)
LEFT JOIN local_steps l ON l.execution_id=r.execution_id
LEFT JOIN task_units u ON u.execution_id=l.execution_id AND u.ordinal=l.latest
LEFT JOIN model_steps m ON m.owner_id=p.owner_id AND m.space_id=p.space_id AND m.task_id=p.task_id
LEFT JOIN candidates c ON c.owner_id=p.owner_id AND c.space_id=p.space_id AND c.task_id=p.task_id
LEFT JOIN unsettled z ON z.owner_id=p.owner_id AND z.space_id=p.space_id AND z.task_id=p.task_id
WHERE p.owner_id=?1 AND (?2 IS NULL OR p.space_id=?2) AND p.parent_task_id IS NULL AND p.root_task_id=p.task_id
-- Page::finish orders the complete visible set (including plans and Studio)
-- before sealing it. Avoid sorting the intermediate task rows a second time.
