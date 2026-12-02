CREATE TABLE os_viewer_checks(
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,schedule bigint NOT NULL,generation integer NOT NULL,
    member bigint NOT NULL REFERENCES os_members(id),request_id text NOT NULL,at timestamptz NOT NULL DEFAULT clock_timestamp(),data jsonb NOT NULL,
    FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation),UNIQUE(schedule,member,request_id)
);
CREATE INDEX os_viewer_history ON os_viewer_checks(schedule,seq DESC);
CREATE INDEX os_viewer_latest ON os_viewer_checks(schedule,generation,(data->>'destination'),(data->>'receiver'),seq DESC);
INSERT INTO os_schema(version) VALUES(5);
