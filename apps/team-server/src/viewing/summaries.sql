-- Select each receiver's first explicit recognition independently of
-- recent observations, which are a rolling history with a separate limit.
WITH runs AS (
    SELECT x.schedule,x.generation,
        CASE WHEN t.released_at IS NOT NULL THEN 'transfer'
             WHEN p.lost_at IS NOT NULL THEN 'lease_expired'
             WHEN p.closed_at IS NOT NULL THEN 'stopped' ELSE 'unknown' END AS origin,
        coalesce(t.released_at,p.lost_at,p.closed_at) AS anchor
    FROM os_schedules s JOIN os_playout_runs x ON x.schedule=s.id
    LEFT JOIN os_playout_runs p ON p.schedule=x.schedule AND p.generation=x.generation-1
    LEFT JOIN os_node_transfers t ON t.schedule=p.schedule AND t.generation=p.generation AND t.phase='released'
    WHERE s.team=$1 AND s.id=$2 AND x.generation>1 AND ($3::integer IS NULL OR x.generation=$3)
    ORDER BY x.generation DESC LIMIT 100
)
SELECT r.generation,r.origin,jsonb_build_object(
    'destination',t.destination,'canvas',t.canvas,'loopback',t.loopback,
    'video_reported',t.first_video_at IS NOT NULL,
    'first_video_report_ms',CASE WHEN t.first_video_at>=r.anchor THEN
        floor(extract(epoch FROM t.first_video_at-r.anchor)*1000)::bigint END,
    'controlled',checks.items->'controlled_receiver',
    'platform',checks.items->'platform_player'
)::text
FROM runs r JOIN os_recovery_targets t USING(schedule,generation)
LEFT JOIN LATERAL (
    SELECT jsonb_object_agg(k.receiver,jsonb_build_object(
        'sequence',v.seq,'connection',v.data->'connection','recognized',v.recognition,
        'sound',v.data->'sound','at_utc',to_char(v.at AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS.MS'),
        'elapsed_ms',CASE WHEN v.at>=r.anchor THEN floor(extract(epoch FROM v.at-r.anchor)*1000)::bigint END
    )) AS items
    FROM (VALUES('controlled_receiver'),('platform_player')) k(receiver)
    CROSS JOIN LATERAL (
        SELECT seq,data,recognition,at FROM os_viewer_checks
        WHERE schedule=t.schedule AND generation=t.generation AND recognition IS NOT NULL
          AND data->>'destination'=t.destination AND data->>'receiver'=k.receiver
        ORDER BY seq LIMIT 1
    ) v
) checks ON true
ORDER BY r.generation DESC,t.destination
