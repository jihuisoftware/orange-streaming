-- Operational telemetry only. Keep separate from accepted billing meters.
CREATE TABLE os_process_minutes (
    schedule bigint NOT NULL,
    generation integer NOT NULL,
    minute bigint NOT NULL CHECK (minute >= 0),
    elapsed_ms bigint NOT NULL CHECK (elapsed_ms >= 0),
    stats jsonb NOT NULL,
    PRIMARY KEY (schedule, generation, minute),
    FOREIGN KEY (schedule, generation) REFERENCES os_playout_runs(schedule, generation)
);
INSERT INTO os_schema(version) VALUES(15);
