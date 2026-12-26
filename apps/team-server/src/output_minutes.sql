-- Per-attempt samples, never a source of billable delivery counters.
CREATE TABLE os_output_minutes (
    schedule bigint NOT NULL,
    generation integer NOT NULL,
    minute bigint NOT NULL CHECK (minute >= 0),
    duration_ms integer NOT NULL CHECK (duration_ms BETWEEN 0 AND 60000),
    closed boolean NOT NULL,
    lanes jsonb NOT NULL CHECK (jsonb_typeof(lanes) = 'array' AND jsonb_array_length(lanes) BETWEEN 1 AND 16),
    PRIMARY KEY (schedule,generation,minute),
    FOREIGN KEY (schedule,generation) REFERENCES os_playout_runs(schedule,generation)
);
INSERT INTO os_schema(version) VALUES(16);
