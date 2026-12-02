CREATE TABLE os_chat_sources(
    schedule bigint PRIMARY KEY REFERENCES os_schedules(id),
    video text NOT NULL, chat text, page text, channel text,
    state text NOT NULL DEFAULT 'waiting', epoch bigint NOT NULL DEFAULT 0,
    due timestamptz NOT NULL DEFAULT clock_timestamp(), lease_until timestamptz,
    last_page timestamptz, last_contact timestamptz, reason text NOT NULL DEFAULT '',
    failures integer NOT NULL DEFAULT 0, gaps integer NOT NULL DEFAULT 0,
    received bigint NOT NULL DEFAULT 0, discarded bigint NOT NULL DEFAULT 0
);
CREATE TABLE os_chat_messages(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    schedule bigint NOT NULL REFERENCES os_chat_sources(schedule) ON DELETE CASCADE,
    external_hash bytea NOT NULL, author_hash bytea, author text, body text,
    posted timestamptz NOT NULL, state text NOT NULL, cue bigint REFERENCES os_live_cues(id),
    UNIQUE(schedule,external_hash)
);
CREATE INDEX os_chat_queue ON os_chat_messages(schedule,id) WHERE state='pending';
CREATE INDEX os_chat_by_author ON os_chat_messages(schedule,author_hash);
CREATE INDEX os_chat_retention ON os_chat_messages(posted);
CREATE TABLE os_chat_bans(
    schedule bigint NOT NULL REFERENCES os_chat_sources(schedule) ON DELETE CASCADE,
    author_hash bytea NOT NULL, since timestamptz NOT NULL, until_time timestamptz NOT NULL,
    PRIMARY KEY(schedule,author_hash)
);
INSERT INTO os_schema(version) VALUES(4);
