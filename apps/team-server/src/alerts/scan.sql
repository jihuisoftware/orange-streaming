-- A single statement snapshot for both opening and closing occurrences.
-- Only the alert service writes these rows. Never lock a publisher lease.
WITH tick AS (SELECT clock_timestamp() AS stamp),
batch AS MATERIALIZED (
    SELECT s.id,s.team,s.attempts AS gen,s.starts,s.ends,t.stamp,w.first_generation,
        floor(extract(epoch FROM t.stamp))::bigint AS sec,
        CASE WHEN s.state='queued' AND s.ends<=extract(epoch FROM t.stamp)
            THEN CASE WHEN s.attempts>0 THEN 'interrupted' ELSE 'missed' END
            ELSE s.state END AS state,
        coalesce(os_publisher_live(s.heartbeat,s.granted_at),false) AS live,
        x.began,x.reason,c.value->'delivery' AS delivery,c.value->'scene_control' AS scene,
        coalesce(c.received_at BETWEEN t.stamp-interval '10 seconds' AND t.stamp,false) AS recent
    FROM os_alert_watch w JOIN os_schedules s ON s.id=w.schedule
    LEFT JOIN os_playout_runs x ON x.schedule=s.id AND x.generation=s.attempts
    LEFT JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
    CROSS JOIN tick t
    WHERE w.schedule>$1 AND w.starts<=floor(extract(epoch FROM t.stamp))
    ORDER BY w.schedule LIMIT 128
), lanes AS MATERIALIZED (
    SELECT b.id,b.gen,d->>'destination' AS slot,d->>'state' AS state,
        CASE WHEN jsonb_typeof(d->'video_age_ms')='number' THEN (d->>'video_age_ms')::numeric END AS video_age,
        -- Only workers reporting both clocks can provide audio evidence.
        CASE WHEN jsonb_typeof(d#>'{tracks,elapsed_ms}')='number'
            AND jsonb_typeof(d#>'{tracks,audio_age_ms}')='number'
            THEN CASE WHEN (d#>>'{tracks,audio_age_ms}')::numeric BETWEEN 0 AND (d#>>'{tracks,elapsed_ms}')::numeric
                 THEN (d#>>'{tracks,audio_age_ms}')::numeric END END AS audio_age,
        CASE WHEN jsonb_typeof(d#>'{tracks,elapsed_ms}')='number'
            AND d#>'{tracks,audio_age_ms}'='null'::jsonb
            THEN (d#>>'{tracks,elapsed_ms}')::numeric END AS awaiting_audio,
        b.sec-coalesce(b.began,b.starts) AS elapsed
    FROM batch b CROSS JOIN LATERAL jsonb_array_elements(
        CASE WHEN jsonb_typeof(b.delivery)='array' THEN b.delivery ELSE '[]'::jsonb END) d
    WHERE b.state IN ('starting','sending') AND b.live AND b.recent AND b.sec<b.ends
      AND d->>'destination' ~ '^[A-Za-z0-9_-]{1,64}$'
), issues AS (
    SELECT id,'late_start' AS kind,'' AS slot FROM batch
      WHERE state IN ('starting','queued') AND sec<ends AND sec-starts>=15 AND gen<=1
        AND (state='starting' OR gen=0)
    UNION ALL
    SELECT id,'lost_node','' FROM batch WHERE sec<ends AND
       ((state IN ('starting','sending') AND NOT live) OR
        (state='queued' AND gen>0 AND coalesce(reason,'')<>'transferred'))
    UNION ALL
    SELECT id,'status_stale','' FROM batch WHERE state='sending' AND live AND sec<ends
        AND NOT recent AND sec-coalesce(began,starts)>=10
    UNION ALL
    SELECT id,'blocked_source','' FROM batch WHERE state='sending' AND live AND recent AND sec<ends
        AND jsonb_typeof(scene->'blocked_by')='object'
    UNION ALL
    SELECT id,'delivery',slot FROM lanes WHERE state IN ('retrying','stopped')
        OR (elapsed>=10 AND state IN ('waiting_source','connecting','waiting_keyframe'))
    UNION ALL
    SELECT id,'no_video',slot FROM lanes WHERE state='sending'
        AND (video_age>$2::bigint OR (video_age IS NULL AND elapsed>=10))
    UNION ALL
    SELECT id,'no_audio',slot FROM lanes WHERE state='sending'
        AND (audio_age>$2::bigint OR awaiting_audio>$2::bigint)
), opened AS (
    INSERT INTO os_alerts(team,schedule,generation,kind,destination,opened)
        SELECT DISTINCT b.team,b.id,b.gen,i.kind,i.slot,b.stamp
        FROM batch b JOIN issues i ON i.id=b.id
        WHERE NOT EXISTS (SELECT 1 FROM os_alerts a WHERE a.schedule=b.id AND (a.generation=b.gen OR i.kind='late_start')
            AND a.kind=i.kind AND a.destination=i.slot AND a.closed IS NULL)
        ON CONFLICT DO NOTHING
), closed AS (
    UPDATE os_alerts a SET closed=b.stamp,
        resolution=CASE WHEN b.state IN ('missed','failed','interrupted','ended','cancelled') THEN 'ended'
            WHEN a.generation<>b.gen AND a.kind<>'late_start' THEN 'replaced'
            ELSE 'recovered' END
    FROM batch b WHERE a.schedule=b.id AND a.closed IS NULL AND (
        b.state IN ('missed','failed','interrupted','ended','cancelled')
        OR (a.generation<>b.gen AND a.kind<>'late_start')
        OR (b.live AND b.state='sending' AND (
            a.kind IN ('late_start','lost_node')
            OR (a.kind='status_stale' AND b.recent)
            OR (a.kind='blocked_source' AND b.recent AND b.scene->'blocked_by'='null'::jsonb)
            OR (a.kind IN ('delivery','no_video') AND EXISTS(
                SELECT 1 FROM lanes l WHERE l.id=b.id AND l.slot=a.destination
                AND l.state='sending' AND l.video_age BETWEEN 0 AND $2::bigint
            ))
            OR (a.kind='no_audio' AND EXISTS(
                SELECT 1 FROM lanes l WHERE l.id=b.id AND l.slot=a.destination
                AND l.state='sending' AND l.audio_age BETWEEN 0 AND $2::bigint
            ))
        ))
    )
), replaced AS (
    -- The reaper and a standby node may both finish between two scans.
    -- Keep that loss, excluding deliberate operator transfers.
    INSERT INTO os_alerts(team,schedule,generation,kind,opened,closed,resolution)
        SELECT b.team,b.id,x.generation,'lost_node',coalesce(x.lost_at,to_timestamp(x.ended)),b.stamp,'replaced'
        FROM batch b JOIN os_playout_runs x ON x.schedule=b.id AND x.generation<b.gen
          AND x.generation>=b.first_generation AND x.ended IS NOT NULL AND x.reason IN ('interrupted','lease_expired')
        WHERE NOT EXISTS (SELECT 1 FROM os_alerts a WHERE a.schedule=b.id AND a.generation=x.generation AND a.kind='lost_node')
), terminal AS (
    INSERT INTO os_alerts(team,schedule,generation,kind,opened,closed,resolution)
        SELECT team,id,gen,state,stamp,stamp,'ended' FROM batch WHERE state IN ('missed','failed','interrupted')
), retired AS (
    DELETE FROM os_alert_watch w USING batch b WHERE w.schedule=b.id
        AND b.state IN ('missed','failed','interrupted','ended','cancelled')
)
SELECT max(id) FROM batch;
