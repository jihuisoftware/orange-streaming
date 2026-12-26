-- Transfer requests never grant a publisher lease. The old generation
-- retains every claim until it has stopped its child or its lease expires.
ALTER TABLE os_node_workers ADD COLUMN transfer_ready boolean NOT NULL DEFAULT false;

CREATE TABLE os_node_transfers (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    team bigint NOT NULL, creator bigint NOT NULL, request_id text NOT NULL,
    schedule bigint NOT NULL, generation integer NOT NULL,
    target bigint NOT NULL, receiver text,
    phase text NOT NULL DEFAULT 'waiting' CHECK(phase IN
        ('waiting','ready','releasing','released','cancelled','expired','aborted')),
    requested_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    ready_at timestamptz, released_at timestamptz,
    FOREIGN KEY(team,creator) REFERENCES os_members(team,id),
    FOREIGN KEY(team,target) REFERENCES os_team_nodes(team,node),
    FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation),
    UNIQUE(team,creator,request_id)
);
CREATE UNIQUE INDEX os_one_transfer ON os_node_transfers(schedule,generation)
    WHERE phase IN ('waiting','ready','releasing','released');
CREATE INDEX os_transfers_target ON os_node_transfers(team,target)
    WHERE phase IN ('waiting','ready','releasing');
CREATE INDEX os_transfer_history ON os_node_transfers(schedule,id DESC);

-- Keep the request's terminal outcome separate from the current schedule.
-- A claim by itself is not evidence that the new worker transmitted media.
CREATE VIEW os_transfer_receipts AS
SELECT t.team,t.schedule,t.generation,t.id,
    jsonb_build_object(
        'id',t.id,'show',t.schedule,'room',s.room,'generation',t.generation,
        'source',src.name,'target',dst.name,'target_node',t.target,
        'actual',n.name,
        'phase',CASE
            WHEN t.phase='released' AND nxt.first_sent_at IS NOT NULL THEN
                CASE WHEN nxt.node=t.target THEN 'sending' ELSE 'fallback' END
            WHEN t.phase='released' AND nxt.ended IS NOT NULL THEN 'aborted'
            WHEN t.phase='released' AND nxt.node IS NOT NULL THEN 'claimed'
            WHEN t.phase='released' AND (s.state<>'queued' OR s.ends<=floor(extract(epoch FROM clock_timestamp()))) THEN 'aborted'
            WHEN t.phase IN ('waiting','ready','releasing') AND
                (s.attempts<>t.generation OR s.state<>'sending' OR NOT os_publisher_live(s.heartbeat,s.granted_at)) THEN 'aborted'
            WHEN t.phase IN ('waiting','ready') AND t.requested_at<=clock_timestamp()-interval '15 seconds' THEN 'expired'
            ELSE t.phase END,
        'requested_ms',floor(extract(epoch FROM t.requested_at)*1000)::bigint,
        'release_to_send_ms',CASE WHEN t.phase='released' AND nxt.first_sent_at>=t.released_at
            THEN floor(extract(epoch FROM nxt.first_sent_at-t.released_at)*1000)::bigint END
    ) AS receipt
FROM os_node_transfers t JOIN os_schedules s ON s.id=t.schedule AND s.team=t.team
JOIN os_playout_runs prev ON prev.schedule=t.schedule AND prev.generation=t.generation
JOIN os_nodes src ON src.id=prev.node JOIN os_nodes dst ON dst.id=t.target
LEFT JOIN os_playout_runs nxt ON nxt.schedule=t.schedule AND nxt.generation=t.generation+1
    AND t.phase='released'
LEFT JOIN os_nodes n ON n.id=nxt.node;
-- Preserve the short priority window even if an older supervisor is still
-- polling during deployment. No trigger ever grants or releases a lease.
CREATE FUNCTION os_guard_transfer_priority() RETURNS trigger LANGUAGE plpgsql AS $body$
BEGIN
    IF NEW.attempts>OLD.attempts AND EXISTS (
        SELECT 1 FROM os_node_transfers t
        WHERE t.schedule=OLD.id AND t.generation=OLD.attempts AND t.phase='released'
          AND t.released_at>clock_timestamp()-interval '3 seconds'
          AND (t.target IS DISTINCT FROM NEW.node OR t.receiver IS DISTINCT FROM NEW.runner)
    ) THEN
        RAISE EXCEPTION 'planned transfer has priority';
    END IF;
    RETURN NEW;
END $body$;
CREATE TRIGGER os_guard_transfer_priority BEFORE UPDATE OF attempts ON os_schedules
    FOR EACH ROW EXECUTE FUNCTION os_guard_transfer_priority();
INSERT INTO os_schema(version) VALUES(19);
