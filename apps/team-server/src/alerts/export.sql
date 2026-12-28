-- One PostgreSQL statement snapshot. All variable substitutions are
-- authorized numeric IDs. A row with position zero represents no alerts.
COPY (
    WITH selected AS (
        SELECT s.id,s.team,s.room,s.starts*1000 AS starts_ms,s.ends*1000 AS ends_ms,
            s.attempts,cardinality(r.targets) AS configured,
            floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS as_of_ms,
            (SELECT floor(extract(epoch FROM checked_at)*1000)::bigint FROM os_alert_health WHERE singleton) AS checked_ms,
            EXISTS(SELECT 1 FROM os_alert_watch WHERE schedule=s.id) AS watched
        FROM os_schedules s JOIN os_routes r ON r.id=s.route AND r.team=s.team AND r.room=s.room
        WHERE s.team={team} AND s.id={show}
    ), occurrences AS (
        SELECT a.id,a.generation,a.kind,a.destination,a.resolution,a.acknowledged_by,
            floor(extract(epoch FROM a.opened)*1000)::bigint AS opened_ms,
            floor(extract(epoch FROM a.closed)*1000)::bigint AS closed_ms,
            floor(extract(epoch FROM a.acknowledged)*1000)::bigint AS ack_ms
        FROM os_alerts a JOIN selected s ON s.id=a.schedule AND s.team=a.team
    ), lanes AS (
        SELECT m.generation,d.lane->>'id' AS name,min(d.ordinal) AS slot,
            count(*) AS minutes,sum((d.lane->>'retries')::bigint) AS retries,
            sum((d.lane->>'skipped_frames')::bigint) AS skipped,
            sum((d.lane->>'lagged_packets')::bigint) AS lost_packets
        FROM selected s JOIN os_output_minutes m ON m.schedule=s.id
            CROSS JOIN LATERAL jsonb_array_elements(m.lanes) WITH ORDINALITY d(lane,ordinal)
        WHERE EXISTS(SELECT 1 FROM occurrences a WHERE a.generation=m.generation AND a.destination=d.lane->>'id')
        GROUP BY m.generation,d.lane->>'id'
        HAVING min(d.ordinal)=max(d.ordinal)
    ), bounds AS (
        SELECT s.id AS schedule,s.team,s.room,s.starts_ms,s.ends_ms,s.attempts,s.configured,s.as_of_ms,s.checked_ms,s.watched,count(a.id) OVER () AS alerts,
            greatest(s.starts_ms+1,least(s.ends_ms,s.as_of_ms),
                max(coalesce(a.closed_ms,CASE WHEN a.id IS NOT NULL THEN s.as_of_ms END)) OVER ()) AS until_ms,
            a.*,x.node,l.slot,l.minutes,l.retries,l.skipped,l.lost_packets
        FROM selected s LEFT JOIN occurrences a ON true
            LEFT JOIN os_playout_runs x ON x.schedule=s.id AND x.generation=a.generation
            LEFT JOIN lanes l ON l.generation=a.generation AND l.name=a.destination
    )
    SELECT 1 AS format,team,room,schedule,starts_ms,ends_ms,attempts,configured,as_of_ms,checked_ms,
        watched::integer AS watched,until_ms,alerts,
        CASE WHEN alerts=0 THEN 0 ELSE row_number() OVER (ORDER BY opened_ms,id) END AS position,
        id AS alert,generation,node,slot,kind,opened_ms,closed_ms,resolution,ack_ms,acknowledged_by,
        coalesce(closed_ms,as_of_ms)-opened_ms AS observed_ms,ack_ms-opened_ms AS response_ms,
        minutes,retries,skipped,lost_packets
    FROM bounds ORDER BY position
) TO STDOUT WITH (FORMAT CSV, HEADER true)
