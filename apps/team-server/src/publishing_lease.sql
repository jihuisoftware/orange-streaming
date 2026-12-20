-- Only new, explicitly negotiated generations set granted_at. Existing
-- publishers and compatible older nodes retain the original grace period.
ALTER TABLE os_schedules ADD COLUMN granted_at timestamptz;
ALTER TABLE os_playout_runs ADD COLUMN last_grant_at timestamptz,
    ADD COLUMN lost_at timestamptz, ADD COLUMN first_sent_at timestamptz;

-- The supervisor starts the six-second media grant BEFORE requesting
-- database ownership. The database retains exclusive ownership for nine.
CREATE FUNCTION os_publisher_live(beat bigint,granted timestamptz)
RETURNS boolean LANGUAGE sql VOLATILE AS $$
    SELECT CASE WHEN granted IS NOT NULL
        THEN clock_timestamp()<granted+interval '9 seconds'
        ELSE beat>=floor(extract(epoch FROM clock_timestamp()))-30 END
$$;

-- The first observed outbound data is a sender-side event. Do not infer
-- viewer playback from this timestamp.
CREATE FUNCTION os_first_media_report() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE os_playout_runs SET first_sent_at=clock_timestamp()
        WHERE schedule=NEW.id AND generation=NEW.attempts AND first_sent_at IS NULL;
    RETURN NEW;
END $$;
CREATE TRIGGER os_record_first_media AFTER UPDATE OF state ON os_schedules
    FOR EACH ROW WHEN(NEW.state='sending' AND OLD.state='starting')
    EXECUTE FUNCTION os_first_media_report();

-- Slot capacity, billing coverage and cleanup must use the same cut-off.
CREATE OR REPLACE VIEW os_node_capacity AS
SELECT n.id,
        CASE WHEN n.slots IS NOT NULL THEN
            (SELECT count(*) FROM os_schedules s WHERE s.node=n.id
                AND s.state IN ('starting','sending','stopping')
                AND os_publisher_live(s.heartbeat,s.granted_at)) < n.slots
        END AS slot_available
    FROM os_nodes n;

CREATE OR REPLACE VIEW os_bill_lines AS
WITH usage AS (
    SELECT u.schedule,count(*) AS observed,count(*) FILTER (WHERE u.sealed) AS sealed,
           sum(u.gpu_engine_ms)::bigint AS gpu_engine_ms,sum(u.gpu_sample_ms)::bigint AS gpu_sample_ms,
           sum(u.programme_frames)*40 AS programme_ms,sum(u.model_calls) AS model_calls,
           sum(o.frames)*40 AS output_ms,sum(o.bytes) AS media_bytes,sum(o.retries) AS retries
    FROM os_usage_generations u CROSS JOIN LATERAL (
       SELECT coalesce(sum((v->>'frames')::bigint),0) AS frames,
              coalesce(sum((v->>'bytes')::bigint),0) AS bytes,
              coalesce(sum((v->>'retries')::bigint),0) AS retries FROM jsonb_each(u.outputs) AS output(k,v)
    ) o GROUP BY u.schedule
), measured AS (
    SELECT s.team,s.room,s.id AS show,s.state,to_char(to_timestamp(s.starts) AT TIME ZONE 'UTC','YYYY-MM') AS month,
           u.gpu_engine_ms,coalesce(u.gpu_sample_ms,0)::bigint AS gpu_sample_ms,
           CASE WHEN r.schedule IS NULL THEN 'unmetered'
                WHEN s.attempts=0 THEN 'unstarted'
                WHEN u.sealed=s.attempts THEN 'complete'
                WHEN s.state IN ('starting','sending','stopping') AND u.observed=s.attempts
                    AND u.sealed=s.attempts-1 AND os_publisher_live(s.heartbeat,s.granted_at) THEN 'live'
                ELSE 'partial' END AS coverage,
           coalesce(u.programme_ms,0)::bigint AS programme_ms,coalesce(u.output_ms,0)::bigint AS output_ms,
           coalesce(u.model_calls,0)::bigint AS model_calls,coalesce(u.media_bytes,0)::bigint AS media_bytes,
           coalesce(u.retries,0)::bigint AS retries,r.programme_fen_hour,r.output_fen_hour,r.model_fen_call,
           CASE WHEN s.state IN ('queued','starting','sending','stopping') AND s.ends>floor(extract(epoch FROM clock_timestamp()))
                THEN ceil((s.ends-s.starts)::numeric*(r.programme_fen_hour+r.output_count*r.output_fen_hour)/3600
                          +r.calls_per_show*r.model_fen_call) ELSE 0 END AS forecast
    FROM os_schedules s LEFT JOIN os_show_rates r ON r.schedule=s.id LEFT JOIN usage u ON u.schedule=s.id
), costs AS (
    SELECT measured.*,coalesce(round((programme_ms::numeric*programme_fen_hour+output_ms::numeric*output_fen_hour)/3600000
                    +model_calls::numeric*model_fen_call),0)::bigint AS cost_fen FROM measured
)
SELECT costs.*,greatest(0,forecast-cost_fen)::bigint AS reserved_fen FROM costs;
INSERT INTO os_schema(version) VALUES(13);
