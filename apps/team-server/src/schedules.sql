ALTER TABLE os_teams ADD COLUMN parallel_limit integer NOT NULL DEFAULT 2 CHECK(parallel_limit BETWEEN 1 AND 128);
CREATE TABLE os_routes(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    team bigint NOT NULL, room bigint NOT NULL, name text NOT NULL,
    fingerprint text NOT NULL, targets text[] NOT NULL,
    seen_at bigint NOT NULL,
    FOREIGN KEY(team,room) REFERENCES os_rooms(team,id),
    UNIQUE(team,room,fingerprint), UNIQUE(team,room,id)
);
CREATE TABLE os_schedules(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    team bigint NOT NULL, room bigint NOT NULL, route bigint NOT NULL,
    creator bigint NOT NULL, request_id text NOT NULL, requested_start bigint NOT NULL,
    starts bigint NOT NULL, ends bigint NOT NULL CHECK(ends>starts),
    revision bigint NOT NULL, draft jsonb NOT NULL,
    state text NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','starting','sending','stopping','ended','cancelled','missed','failed','interrupted')),
    heartbeat bigint, attempts integer NOT NULL DEFAULT 0, sent boolean NOT NULL DEFAULT false,
    runner text NOT NULL DEFAULT '',
    FOREIGN KEY(team,creator) REFERENCES os_members(team,id),
    FOREIGN KEY(team,room,route) REFERENCES os_routes(team,room,id),
    UNIQUE(team,creator,request_id)
);
CREATE INDEX os_schedule_dispatch ON os_schedules(route,starts) WHERE state='queued';
CREATE INDEX os_schedule_room ON os_schedules(team,room,starts);
CREATE TABLE os_live_outputs(target text PRIMARY KEY, schedule bigint NOT NULL REFERENCES os_schedules(id));
CREATE TABLE os_playout_runs(
    schedule bigint NOT NULL REFERENCES os_schedules(id), generation integer NOT NULL, runner text NOT NULL,
    began bigint NOT NULL, ended bigint, reason text, PRIMARY KEY(schedule,generation)
);
INSERT INTO os_schema(version) VALUES(2);
