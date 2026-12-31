-- Runtime query, never installed into the CTSK schema. Aggregate current
-- executions once per project. Only console.detail enumerates their steps.
WITH local_progress AS (
    SELECT r.execution_id, count(*) AS total, sum(u.state='completed') AS done,
           max(u.ordinal) FILTER (WHERE u.state NOT IN ('queued','blocked')) AS latest
    FROM task_runs r JOIN tasks t USING(owner_id,space_id,task_id,session_id)
    JOIN task_units u USING(execution_id)
    WHERE r.owner_id=?1 AND r.space_id=?2 AND r.attempt=t.acceptance_revision /* key:r */
      AND json_extract(t.grant_json,'$.plan_ref') IS NULL
    GROUP BY r.execution_id
), plan_progress AS (
    -- Each round records at most one model dispatch and one local operation.
    -- SQLite takes the bare columns from the row with the single max().
    SELECT j.task_id, j.tool_name, j.state, j.step,
           sum(j.tool_name<>'model' AND j.state='completed') AS done,
           max(2*j.step+(j.tool_name<>'model')) AS latest
    FROM tool_journal j JOIN tasks t USING(owner_id,space_id,task_id,session_id)
    WHERE j.owner_id=?1 AND j.space_id=?2 AND j.privacy_mode='local_only' /* key:j */
      AND json_extract(t.grant_json,'$.plan_ref') IS NOT NULL
      AND j.scope_json=t.scope_json AND j.parent_execution_id IS NULL
      AND j.tool_version IN ('project_loop_v1','project_loop_call_v1')
      AND json_extract(j.request_json,'$.binding')=t.submit_hash
    GROUP BY j.task_id
), candidates AS (
    SELECT d.task_id, json_group_array(json_array(d.deliverable_id,d.version,d.sha256,d.state,a.candidate_digest)
        ORDER BY d.deliverable_id,d.version) AS seal
    FROM deliverables d JOIN tasks t USING(owner_id,space_id,task_id)
    LEFT JOIN artifact_outputs a USING(owner_id,space_id,task_id,deliverable_id,version)
    WHERE d.owner_id=?1 AND d.space_id=?2 /* key:d */ AND coalesce(a.attempt,d.version)=t.acceptance_revision
    GROUP BY d.task_id
)
SELECT p.summary,
       x.task_id IS NOT NULL OR EXISTS(SELECT 1 FROM artifact_inputs i
          WHERE i.owner_id=p.owner_id AND i.space_id=p.space_id AND i.task_id=p.task_id)
       -- A later amendment cannot clear a completed run's source checks.
       OR EXISTS(SELECT 1 FROM task_runs past
          JOIN task_units first_unit ON first_unit.execution_id=past.execution_id
          JOIN execution_routes route ON route.execution_id=past.execution_id
          WHERE past.owner_id=p.owner_id AND past.space_id=p.space_id AND past.task_id=p.task_id
            AND first_unit.ordinal=1 AND first_unit.state='completed'
            AND json_type(route.route,'$.knowledgePolicy')='array'),
       p.session_id,json_extract(p.grant_json,'$.plan_ref') AS plan_ref,
       coalesce(l.done,m.done,0),l.total,coalesce(l.latest,m.step),
       coalesce(u.unit,m.tool_name),coalesce(u.state,m.state),
       json_array(t.evaluation_revision,r.execution_id,p.submit_hash,c.seal,x.proof,
          l.done,l.total,l.latest,u.state,m.done,m.latest,m.state,g.gate_revision),
       g.held AS dispatch_held, EXISTS(SELECT 1 FROM task_units b WHERE b.execution_id=g.run_id AND b.state='running') AS dispatch_busy
FROM project_status p JOIN tasks t USING(owner_id,space_id,task_id)
LEFT JOIN dispatch_gates g ON g.owner_id=p.owner_id AND g.space_id=p.space_id AND g.task_id=p.task_id
LEFT JOIN task_runs r ON r.owner_id=p.owner_id AND r.space_id=p.space_id AND r.task_id=p.task_id
    AND r.attempt=p.acceptance_revision
LEFT JOIN projection_selections x ON x.owner_id=p.owner_id AND x.task_id=p.task_id
LEFT JOIN local_progress l ON l.execution_id=r.execution_id
LEFT JOIN task_units u ON u.execution_id=l.execution_id AND u.ordinal=l.latest
LEFT JOIN plan_progress m ON m.task_id=p.task_id
LEFT JOIN candidates c ON c.task_id=p.task_id
WHERE p.owner_id=?1 AND p.space_id=?2 /* key:p */ AND p.parent_task_id IS NULL AND p.root_task_id=p.task_id
ORDER BY p.created_at_ms DESC,p.task_id
