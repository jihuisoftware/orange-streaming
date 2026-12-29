-- Identify the bounded set before projecting any frozen programme fields.
-- The two limits are independent so a long series cannot hide active shows.
WITH scoped AS (
    SELECT s.id,s.starts,s.state='queued' AS queued,
           CASE WHEN s.state='queued' THEN s.starts ELSE s.ends END AS boundary
    FROM os_schedules s
    JOIN os_node_routes nr ON nr.team=s.team AND nr.room=s.room
        AND nr.route=s.route AND nr.node=$2
    WHERE s.team=$1 AND (
        (s.state IN ('starting','sending','stopping') AND (s.node=$2 OR s.id=ANY($3::bigint[])))
        OR (s.state='queued' AND s.ends>$4 AND s.starts<$5)
    )
), ranked AS (
    SELECT id,queued,count(*) OVER (PARTITION BY queued) AS total,
        row_number() OVER (PARTITION BY queued ORDER BY boundary,id) AS rank
    FROM scoped
)
SELECT s.id,s.team,s.room,s.route,s.starts,s.ends,s.attempts,s.state,
       s.asset_digest,s.default_actor_digest,s.scene_digest,s.preferred_model,
       s.draft->>'opening' AS opening,
       coalesce(jsonb_array_length(s.draft #> '{rundown,items}'),0)>0 AS has_items,
       coalesce(p.needs_capture,false) AS needs_capture,v.required_voice,
       coalesce(w.transfer_ready,false) AS transfer_ready,
       s.granted_at IS NOT NULL AS modern,
       coalesce(os_publisher_live(s.heartbeat,s.granted_at),false) AS live,
       r.queued,r.total
FROM ranked r JOIN os_schedules s ON s.id=r.id AND s.team=$1
LEFT JOIN os_scenes p ON p.team=s.team AND p.digest=s.scene_digest
LEFT JOIN os_show_voices v ON v.id=s.id
LEFT JOIN os_node_workers w ON w.route=s.route AND w.node=s.node AND w.runner=s.runner
WHERE r.rank<=$6
ORDER BY r.queued,r.rank
