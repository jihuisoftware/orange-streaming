-- Count an accepted handoff on the target until its exact receiver takes
-- over or the existing priority expires. Waiting and acknowledged requests
-- alone never reserve capacity. No claim, worker grant or billing row is made.
CREATE INDEX os_transfer_capacity_target ON os_node_transfers(target,schedule,generation)
    WHERE phase IN ('releasing','released');

CREATE VIEW os_transfer_holds AS
    SELECT t.team,t.target,t.receiver,t.schedule,t.generation,t.phase,s.route
    FROM os_node_transfers t JOIN os_schedules s
      ON s.team=t.team AND s.id=t.schedule AND s.attempts=t.generation
    WHERE t.phase IN ('releasing','released') AND t.receiver IS NOT NULL
      AND s.ends>floor(extract(epoch FROM clock_timestamp()))
      AND ((t.phase='releasing' AND s.state='sending' AND os_publisher_live(s.heartbeat,s.granted_at))
        OR (t.phase='released' AND s.state='queued'
            AND t.released_at>clock_timestamp()-interval '3 seconds'));

-- Only the named receiver of this exact released booking can consume its
-- own seat. Other teams see the same availability flag as before.
CREATE FUNCTION os_node_slot_available(host_id bigint,show_id bigint,worker_id text)
RETURNS boolean LANGUAGE sql VOLATILE AS $body$
    SELECT CASE WHEN n.slots IS NOT NULL THEN
        (SELECT count(*) FROM os_schedules s WHERE s.node=n.id
            AND s.state IN ('starting','sending','stopping')
            AND os_publisher_live(s.heartbeat,s.granted_at))
        + (SELECT count(*) FROM os_transfer_holds h WHERE h.target=n.id
            AND (h.phase<>'released' OR h.schedule IS DISTINCT FROM show_id
                 OR h.receiver IS DISTINCT FROM worker_id)) < n.slots
        END
    FROM os_nodes n WHERE n.id=host_id
$body$;

-- Until release the source is already counted by the ordinary team limit.
CREATE FUNCTION os_team_slot_available(owner_id bigint,show_id bigint,host_id bigint,worker_id text,seat_limit integer)
RETURNS boolean LANGUAGE sql VOLATILE AS $body$
    SELECT (SELECT count(*) FROM os_schedules s WHERE s.team=owner_id
                AND s.state IN ('starting','sending','stopping'))
         + (SELECT count(*) FROM os_transfer_holds h WHERE h.team=owner_id AND h.phase='released'
                AND (h.schedule IS DISTINCT FROM show_id OR h.target IS DISTINCT FROM host_id
                    OR h.receiver IS DISTINCT FROM worker_id)) < seat_limit
$body$;

CREATE OR REPLACE VIEW os_node_capacity AS
    SELECT n.id,os_node_slot_available(n.id,NULL,NULL) AS slot_available FROM os_nodes n;

-- Never make the old publisher wait behind a busy target. Serialize the
-- final capacity decision with ordinary claims and other teams' moves.
-- The caller acts on the phase returned by UPDATE ... RETURNING.
CREATE FUNCTION os_guard_transfer_capacity() RETURNS trigger LANGUAGE plpgsql AS $body$
BEGIN
    PERFORM n.id FROM os_nodes n JOIN os_team_nodes p ON p.node=n.id
        WHERE n.id=NEW.target AND p.team=NEW.team AND NOT p.draining
        FOR NO KEY UPDATE OF n SKIP LOCKED FOR SHARE OF p SKIP LOCKED;
    IF NOT FOUND OR NEW.receiver IS NULL
        OR NEW.ready_at IS NULL OR NEW.ready_at<=clock_timestamp()-interval '3 seconds'
        OR NEW.requested_at<=clock_timestamp()-interval '15 seconds'
        OR os_node_slot_available(NEW.target,NULL,NULL) IS FALSE THEN
        NEW.phase:='aborted';
    END IF;
    RETURN NEW;
END $body$;
CREATE TRIGGER os_guard_transfer_capacity BEFORE UPDATE OF phase ON os_node_transfers
    FOR EACH ROW WHEN (OLD.phase='ready' AND NEW.phase='releasing')
    EXECUTE FUNCTION os_guard_transfer_capacity();

INSERT INTO os_schema(version) VALUES(28);
