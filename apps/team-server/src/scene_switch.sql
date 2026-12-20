-- An applied operation is distinct from a queued request. Retain the frame
-- clock and output choice even when the transient controller snapshot expires.
CREATE TABLE os_scene_changes(
    schedule bigint NOT NULL, generation integer NOT NULL,
    revision bigint NOT NULL CHECK(revision>0),
    receipt bigint NOT NULL UNIQUE REFERENCES os_live_cues(id),
    output text NOT NULL CHECK(output IN ('primary','backup','slate')),
    sample_48k bigint NOT NULL CHECK(sample_48k>=0),
    elapsed_ms bigint NOT NULL CHECK(elapsed_ms>=0),
    applied timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(schedule,generation,revision),
    FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation)
);
INSERT INTO os_schema(version) VALUES(11);
