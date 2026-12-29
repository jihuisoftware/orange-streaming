-- Aggregate the complete scoped month before either independent page.
-- Keep the frozen per-show rounding, including zero-priced historical rows.
WITH month_rows AS MATERIALIZED (
    SELECT * FROM os_checked_bill_lines WHERE team=$1 AND month=$2
), totals AS (
    SELECT coalesce(sum(cost_fen),0)::bigint AS spent,
           coalesce(sum(cost_fen+reserved_fen),0)::bigint AS committed
    FROM month_rows
), scoped AS MATERIALIZED (
    SELECT * FROM month_rows WHERE $3::bigint IS NULL OR room=$3
), rooms AS MATERIALIZED (
    SELECT room, count(*) AS shows,
           count(*) FILTER (WHERE coverage='partial') AS partial,
           count(*) FILTER (WHERE coverage='unmetered') AS unmetered,
           count(*) FILTER (WHERE coverage='live') AS live,
           sum(cost_fen)::bigint AS cost_fen, sum(reserved_fen)::bigint AS reserved_fen,
           sum(rejected)::bigint AS rejected,
           sum(programme_ms)::bigint AS programme_ms, sum(output_ms)::bigint AS output_ms,
           sum(model_calls)::bigint AS model_calls, sum(media_bytes)::bigint AS media_bytes,
           sum(retries)::bigint AS retries, sum(gpu_engine_ms)::bigint AS gpu_engine_ms,
           sum(gpu_sample_ms)::bigint AS gpu_sample_ms
    FROM scoped GROUP BY room
), scope_totals AS (
    SELECT count(*) AS room_count,
           count(*) FILTER (WHERE partial>0 OR unmetered>0 OR rejected>0) AS flagged,
           coalesce(sum(shows),0)::bigint AS show_count,
           coalesce(sum(cost_fen),0)::bigint AS scope_fen,
           coalesce(sum(reserved_fen),0)::bigint AS scope_reserved,
           coalesce(sum(rejected),0)::bigint AS scope_rejected,
           coalesce(sum(partial+unmetered),0)::bigint AS unknown,
           coalesce(sum(programme_ms),0)::bigint AS scope_programme,
           coalesce(sum(output_ms),0)::bigint AS scope_output,
           coalesce(sum(model_calls),0)::bigint AS scope_calls,
           coalesce(sum(media_bytes),0)::bigint AS scope_bytes,
           coalesce(sum(retries),0)::bigint AS scope_retries,
           sum(gpu_engine_ms)::bigint AS scope_gpu,
           coalesce(sum(gpu_sample_ms),0)::bigint AS scope_sample
    FROM rooms
), selected_rooms AS (
    SELECT rooms.*,
           CASE $7::text WHEN 'programme' THEN programme_ms
                         WHEN 'retries' THEN retries
                         ELSE cost_fen+reserved_fen END AS rank_value
    FROM rooms
    WHERE NOT $6::boolean OR partial>0 OR unmetered>0 OR rejected>0
    ORDER BY rank_value DESC, room
    LIMIT $8 OFFSET $5
), page AS (
    SELECT * FROM scoped WHERE show>$4 ORDER BY show LIMIT 101
)
SELECT totals.*, scope_totals.*, page.*,
       -- Only the first row carries the room list, even with an empty show page.
       CASE WHEN row_number() OVER (ORDER BY show)=1 THEN
           (SELECT coalesce(jsonb_agg(to_jsonb(s)-'rank_value' ORDER BY rank_value DESC,room),'[]'::jsonb)::text
            FROM selected_rooms s) END AS room_rows
FROM totals CROSS JOIN scope_totals LEFT JOIN page ON true
ORDER BY show
