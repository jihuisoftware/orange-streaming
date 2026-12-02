CREATE TABLE IF NOT EXISTS os_schema(version integer PRIMARY KEY);
CREATE TABLE os_teams(
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 120)
);
CREATE TABLE os_members(
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  team bigint NOT NULL REFERENCES os_teams(id),
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
  role text NOT NULL CHECK(role IN ('admin','operator','viewer')),
  active boolean NOT NULL DEFAULT true,
  token_hash bytea UNIQUE CHECK(octet_length(token_hash)=32),
  UNIQUE(team,id)
);
CREATE UNIQUE INDEX os_active_names ON os_members(team,lower(name)) WHERE active;
CREATE TABLE os_rooms(
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  team bigint NOT NULL REFERENCES os_teams(id),
  title text NOT NULL, opening text NOT NULL, rundown jsonb NOT NULL,
  revision bigint NOT NULL DEFAULT 1,
  created_by bigint NOT NULL, request_id text NOT NULL, request_hash bytea NOT NULL,
  FOREIGN KEY(team,created_by) REFERENCES os_members(team,id),
  UNIQUE(team,created_by,request_id),
  UNIQUE(team,id)
);
CREATE TABLE os_events(
  sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  team bigint NOT NULL REFERENCES os_teams(id),
  member bigint NOT NULL,
  at timestamptz NOT NULL DEFAULT clock_timestamp(),
  action text NOT NULL, subject bigint NOT NULL, detail text NOT NULL,
  FOREIGN KEY(team,member) REFERENCES os_members(team,id)
);
CREATE INDEX os_event_feed ON os_events(team,sequence);
INSERT INTO os_schema(version) VALUES(1);
