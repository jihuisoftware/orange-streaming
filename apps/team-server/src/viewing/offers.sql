-- The sample can remain cached across lease heartbeats. Age it from the
-- last change, then add the age of the last video write on this connection.
SELECT t.destination,t.loopback,(d->>'connection')::bigint,
    s.scene_digest IS NOT NULL,x.scene_output,(c.value->'scene_control')::text
FROM os_schedules s JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
JOIN os_playout_runs x ON x.schedule=c.schedule AND x.generation=c.generation
JOIN os_recovery_targets t ON t.schedule=c.schedule AND t.generation=c.generation
CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(c.value->'delivery')='array' THEN c.value->'delivery' END) d
WHERE s.team=$1 AND s.id=$2 AND s.attempts=$3 AND s.state='sending' AND x.ended IS NULL
    AND os_publisher_live(s.heartbeat,s.granted_at) AND s.ends>extract(epoch FROM clock_timestamp())
    AND d->>'destination'=t.destination AND t.first_video_at IS NOT NULL
    AND d->>'state'='sending' AND jsonb_typeof(d->'connection')='number' AND (d->>'connection')::bigint>0
    AND jsonb_typeof(d->'video_age_ms')='number'
    AND c.received_at<=clock_timestamp() AND (d->>'video_age_ms')::numeric>=0
    AND extract(epoch FROM clock_timestamp()-c.received_at)*1000+(d->>'video_age_ms')::numeric<=$4::bigint
    AND NOT EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=c.schedule AND q.generation=c.generation
                   AND q.kind='scene_switch' AND q.state IN ('queued','claimed'))
