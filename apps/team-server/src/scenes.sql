-- Scene packages are content-addressed within one team. Keep individual
-- PostgreSQL values small even when the original media exceeds 1 GiB.
CREATE TABLE os_scenes(
 team bigint NOT NULL REFERENCES os_teams(id),
 digest text NOT NULL CHECK(length(digest)=64), name text NOT NULL,
 bytes bigint NOT NULL CHECK(bytes>0), layers integer NOT NULL,
 media_files integer NOT NULL,host text CHECK(length(host)=64),needs_capture boolean NOT NULL,
 creator bigint NOT NULL,created timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(team,digest), FOREIGN KEY(team,creator) REFERENCES os_members(team,id)
);
CREATE TABLE os_scene_chunks(
 team bigint NOT NULL,digest text NOT NULL,part integer NOT NULL CHECK(part>=0),
 payload bytea NOT NULL CHECK(octet_length(payload) BETWEEN 1 AND 1048576),
 PRIMARY KEY(team,digest,part),FOREIGN KEY(team,digest) REFERENCES os_scenes(team,digest)
);
ALTER TABLE os_rooms ADD COLUMN scene_digest text, ADD COLUMN backup_digest text,
 ADD FOREIGN KEY(team,scene_digest) REFERENCES os_scenes(team,digest),
 ADD FOREIGN KEY(team,backup_digest) REFERENCES os_scenes(team,digest),
 ADD CHECK(backup_digest IS NULL OR scene_digest IS NOT NULL);
ALTER TABLE os_schedules ADD COLUMN scene_digest text, ADD COLUMN backup_digest text,
 ADD FOREIGN KEY(team,scene_digest) REFERENCES os_scenes(team,digest),
 ADD FOREIGN KEY(team,backup_digest) REFERENCES os_scenes(team,digest),
 ADD CHECK(backup_digest IS NULL OR scene_digest IS NOT NULL);
ALTER TABLE os_routes ADD COLUMN needs_source boolean NOT NULL DEFAULT false;
ALTER TABLE os_node_workers ADD COLUMN scene_protocol integer NOT NULL DEFAULT 0;
ALTER TABLE os_playout_runs ADD COLUMN scene_output text CHECK(scene_output IN ('primary','backup','slate'));
-- A pre-upgrade worker must not replace a scheduled scene with a full-screen character.
CREATE FUNCTION os_require_scene_protocol() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='INSERT' THEN
        IF NOT EXISTS(SELECT 1 FROM os_rooms r WHERE r.id=NEW.room AND r.team=NEW.team
            AND r.scene_digest IS NOT DISTINCT FROM NEW.scene_digest AND r.backup_digest IS NOT DISTINCT FROM NEW.backup_digest) THEN
            RAISE EXCEPTION 'missing or stale scene selection';
        END IF;
    ELSIF NEW.scene_digest IS NOT NULL AND NEW.attempts>OLD.attempts AND NOT EXISTS(
        SELECT 1 FROM os_node_workers w WHERE w.route=NEW.route AND w.node=NEW.node
         AND w.runner=NEW.runner AND w.scene_protocol>=1) THEN
        RAISE EXCEPTION 'playout worker requires scene support';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER os_check_scene BEFORE INSERT OR UPDATE OF attempts ON os_schedules
    FOR EACH ROW EXECUTE FUNCTION os_require_scene_protocol();
CREATE OR REPLACE VIEW os_show_voices AS
 SELECT s.id,CASE WHEN s.scene_digest IS NOT NULL AND p.host IS NULL THEN NULL
    ELSE nullif(s.draft->'rundown'->'presenters'->coalesce(s.asset_digest,s.default_actor_digest)->'voice'->>'id','') END AS required_voice
 FROM os_schedules s LEFT JOIN os_scenes p ON p.team=s.team AND p.digest=s.scene_digest;
INSERT INTO os_schema(version) VALUES(10);
