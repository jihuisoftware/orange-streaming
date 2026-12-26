WITH incoming AS (
SELECT * FROM jsonb_to_recordset($3::text::jsonb)
    AS r(minute bigint,duration_ms integer,closed boolean,lanes jsonb)
)
INSERT INTO os_output_minutes(schedule,generation,minute,duration_ms,closed,lanes)
SELECT $1,$2,i.minute,i.duration_ms,i.closed,i.lanes FROM incoming i
WHERE NOT EXISTS (SELECT 1 FROM os_output_minutes old
    WHERE old.schedule=$1 AND old.generation=$2 AND old.minute=i.minute AND old.closed)
ON CONFLICT(schedule,generation,minute) DO UPDATE SET
duration_ms=excluded.duration_ms,closed=excluded.closed,lanes=excluded.lanes
WHERE NOT os_output_minutes.closed AND
(excluded.duration_ms>os_output_minutes.duration_ms OR
(excluded.duration_ms=os_output_minutes.duration_ms AND excluded.closed))
