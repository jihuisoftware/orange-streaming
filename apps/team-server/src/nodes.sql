CREATE TABLE os_nodes (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL UNIQUE,
    slots integer CHECK(slots BETWEEN 1 AND 128),
    hardware jsonb NOT NULL
);
CREATE TABLE os_team_nodes (
    team bigint NOT NULL REFERENCES os_teams(id),
    node bigint NOT NULL REFERENCES os_nodes(id),
    draining boolean NOT NULL DEFAULT false,
    revision bigint NOT NULL DEFAULT 1,
    PRIMARY KEY(team,node)
);
CREATE TABLE os_node_routes (
    team bigint NOT NULL, room bigint NOT NULL, route bigint NOT NULL, node bigint NOT NULL,
    PRIMARY KEY(route,node),
    FOREIGN KEY(team,node) REFERENCES os_team_nodes(team,node),
    FOREIGN KEY(team,room,route) REFERENCES os_routes(team,room,id)
);
CREATE INDEX os_node_routes_room ON os_node_routes(team,room);
CREATE TABLE os_node_workers (
    route bigint NOT NULL, node bigint NOT NULL, runner text NOT NULL, seen_at bigint NOT NULL,
    PRIMARY KEY(route,node,runner),
    FOREIGN KEY(route,node) REFERENCES os_node_routes(route,node)
);
CREATE INDEX os_node_workers_age ON os_node_workers(seen_at);
ALTER TABLE os_schedules ADD COLUMN node bigint REFERENCES os_nodes(id);
ALTER TABLE os_playout_runs ADD COLUMN node bigint REFERENCES os_nodes(id);
CREATE INDEX os_schedules_node_active ON os_schedules(node,heartbeat)
    WHERE state IN ('starting','sending','stopping');
CREATE VIEW os_node_capacity AS
    SELECT n.id,
        CASE WHEN n.slots IS NOT NULL THEN
            (SELECT count(*) FROM os_schedules s WHERE s.node=n.id
                AND s.state IN ('starting','sending','stopping')
                AND s.heartbeat>=floor(extract(epoch from clock_timestamp()))-30) < n.slots
        END AS slot_available
    FROM os_nodes n;
-- Old binaries may still be running during an upgrade. Only registered workers may
-- acquire a new generation. Existing bookings and already granted leases are preserved.
CREATE FUNCTION os_require_registered_runner() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.attempts > OLD.attempts AND NOT EXISTS (
        SELECT 1 FROM os_node_workers WHERE node=NEW.node AND route=NEW.route AND runner=NEW.runner
    ) THEN
        RAISE EXCEPTION 'playout worker requires node registration';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER os_check_playout_node BEFORE UPDATE OF attempts ON os_schedules
    FOR EACH ROW EXECUTE FUNCTION os_require_registered_runner();
INSERT INTO os_schema(version) VALUES(7);
