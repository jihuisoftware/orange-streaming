-- A fresh process may advertise a single approved scene version. No
-- native handles, device names or authorization material live in this DB.
ALTER TABLE os_node_workers ADD COLUMN bound_scene text
    CHECK(bound_scene IS NULL OR (scene_protocol >= 2 AND bound_scene ~ '^[0-9a-f]{64}$'));
CREATE INDEX os_bound_workers ON os_node_workers(route,bound_scene,seen_at) WHERE bound_scene IS NOT NULL;
CREATE VIEW os_capture_workers AS
 SELECT r.team,r.room,w.route,w.node,w.runner,w.bound_scene,w.seen_at,cap.slot_available,w.voices
 FROM os_node_workers w JOIN os_node_routes r ON r.node=w.node AND r.route=w.route
 JOIN os_team_nodes t ON t.team=r.team AND t.node=r.node
 JOIN os_node_capacity cap ON cap.id=r.node
 WHERE w.scene_protocol>=2 AND w.bound_scene IS NOT NULL AND NOT t.draining
 AND w.seen_at>=floor(extract(epoch FROM clock_timestamp()))::bigint-15;

-- Older supervisors cannot tell a local capture grant from a portable
-- scene. New unbound supervisors can still run the frozen silent backup.
CREATE FUNCTION os_check_capture_protocol() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NEW.attempts>OLD.attempts AND NEW.scene_digest IS NOT NULL
    AND EXISTS(SELECT 1 FROM os_scenes WHERE team=NEW.team AND digest=NEW.scene_digest AND needs_capture)
    AND NOT EXISTS(SELECT 1 FROM os_node_workers w WHERE w.route=NEW.route AND w.node=NEW.node
        AND w.runner=NEW.runner AND w.scene_protocol>=2) THEN
    RAISE EXCEPTION 'playout worker requires guarded capture support';
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER os_check_capture BEFORE UPDATE OF attempts ON os_schedules
    FOR EACH ROW EXECUTE FUNCTION os_check_capture_protocol();
INSERT INTO os_schema(version) VALUES(12);
