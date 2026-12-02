ALTER TABLE os_routes ADD COLUMN actor_digest text CHECK(length(actor_digest)=64);
ALTER TABLE os_node_workers ADD COLUMN voices jsonb CHECK(jsonb_typeof(voices)='array');
ALTER TABLE os_schedules ADD COLUMN default_actor_digest text CHECK(length(default_actor_digest)=64);
CREATE VIEW os_show_voices AS
    SELECT s.id, nullif(s.draft->'rundown'->'presenters'->coalesce(s.asset_digest,s.default_actor_digest)
        ->'voice'->>'id','') AS required_voice
    FROM os_schedules s;
INSERT INTO os_schema(version) VALUES(8);
