ALTER TABLE os_teams ADD COLUMN usage_policy jsonb NOT NULL DEFAULT '{}',
                     ADD COLUMN usage_revision bigint NOT NULL DEFAULT 1;
CREATE TABLE os_show_rates(
    schedule bigint PRIMARY KEY REFERENCES os_schedules(id),
    programme_fen_hour bigint NOT NULL,output_fen_hour bigint NOT NULL,model_fen_call bigint NOT NULL,
    calls_per_show bigint NOT NULL, output_count integer NOT NULL
);
CREATE TABLE os_usage_generations(
    schedule bigint NOT NULL,generation integer NOT NULL,sequence bigint NOT NULL,
    programme_frames bigint NOT NULL,model_calls bigint NOT NULL,outputs jsonb NOT NULL,
    gpu_engine_ms bigint,gpu_sample_ms bigint NOT NULL,
    sealed boolean NOT NULL,seen timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(schedule,generation),FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation)
);
CREATE VIEW os_bill_lines AS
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
                    AND u.sealed=s.attempts-1 AND s.heartbeat>=floor(extract(epoch FROM clock_timestamp()))-30 THEN 'live'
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
INSERT INTO os_schema(version) VALUES(3);
CREATE TABLE os_live_cues(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,schedule bigint NOT NULL,generation integer NOT NULL,creator bigint NOT NULL REFERENCES os_members(id),
    request_id text NOT NULL,hash bytea NOT NULL,kind text NOT NULL,payload jsonb,
    state text NOT NULL DEFAULT 'queued',expires timestamptz NOT NULL DEFAULT clock_timestamp()+interval '15 seconds',
    UNIQUE(schedule,creator,request_id),FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation)
);
CREATE INDEX os_cue_dispatch ON os_live_cues(schedule,generation,id) WHERE state='queued';
CREATE TABLE os_control_status(schedule bigint PRIMARY KEY REFERENCES os_schedules(id),generation integer NOT NULL,value jsonb NOT NULL);
