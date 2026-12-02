CREATE TABLE os_assets(
    team bigint NOT NULL REFERENCES os_teams(id),digest text NOT NULL CHECK(length(digest)=64),
    asset_id text NOT NULL,version text NOT NULL,name text NOT NULL,attribution text NOT NULL,
    format text NOT NULL,bytes integer NOT NULL CHECK(bytes>0),payload bytea NOT NULL CHECK(octet_length(payload)=bytes),
    creator bigint NOT NULL,created timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(team,digest),UNIQUE(team,asset_id,version),FOREIGN KEY(team,creator) REFERENCES os_members(team,id)
);
ALTER TABLE os_rooms ADD COLUMN asset_digest text,ADD FOREIGN KEY(team,asset_digest) REFERENCES os_assets(team,digest);
ALTER TABLE os_schedules ADD COLUMN asset_digest text,ADD FOREIGN KEY(team,asset_digest) REFERENCES os_assets(team,digest);
INSERT INTO os_schema(version) VALUES(6);
