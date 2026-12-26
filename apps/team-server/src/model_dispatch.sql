-- Scheduling is opt-in. A null tag preserves the existing first-claim
-- behaviour, including every booking made before this migration.
ALTER TABLE os_schedules ADD COLUMN preferred_model text
    CHECK (preferred_model IS NULL OR octet_length(preferred_model) BETWEEN 1 AND 256);
ALTER TABLE os_playout_runs ADD COLUMN model_dispatch text
    CHECK (model_dispatch IN ('matched','fallback','timeout','recovery'));
-- Different releases of a built-in character may advertise the same
-- route. Keep each supervisor's actual digest alongside its own voice list.
ALTER TABLE os_node_workers ADD COLUMN actor_digest text
    CHECK (actor_digest IS NULL OR actor_digest ~ '^[0-9a-f]{64}$');

-- A fresh advertisement belongs to one supervisor. Reusing the same
-- logical node name never grants another process its predecessor's tags.
CREATE FUNCTION os_model_state(route_id bigint, node_id bigint, runner_id text,
                               tag text, at_sec bigint)
RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN tag IS NULL OR tag='' THEN NULL
        ELSE coalesce((
            SELECT CASE
                WHEN w.seen_at<at_sec-15 THEN 'stale'
                WHEN NOT coalesce(tag=ANY(m.requested),false) THEN 'not_advertised'
                WHEN m.checked_at NOT BETWEEN at_sec-90 AND at_sec THEN 'stale'
                WHEN m.installed IS NULL THEN 'unavailable'
                WHEN tag=ANY(m.installed) THEN 'present'
                ELSE 'missing' END
            FROM os_node_workers w
            LEFT JOIN os_node_model_checks m USING(route,node,runner)
            WHERE w.route=route_id AND w.node=node_id AND w.runner=runner_id
        ),'stale') END
$$;
INSERT INTO os_schema(version) VALUES(18);
