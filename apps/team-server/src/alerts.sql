-- Monitor all new schedules, including shows whose worker never starts.
-- Existing live or future bookings join the watch list on upgrade. Do not
-- create retrospective alerts from old closed or abandoned schedules.
CREATE TABLE os_alert_watch(
    schedule bigint PRIMARY KEY REFERENCES os_schedules(id) ON DELETE CASCADE,
    starts bigint NOT NULL,
    first_generation integer NOT NULL DEFAULT 0
);
CREATE INDEX os_alert_watch_due ON os_alert_watch(starts,schedule);

CREATE TABLE os_alert_health(
    singleton boolean PRIMARY KEY CHECK(singleton),
    checked_at timestamptz
);
INSERT INTO os_alert_health(singleton) VALUES(true);

CREATE TABLE os_alerts(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    team bigint NOT NULL REFERENCES os_teams(id),
    schedule bigint NOT NULL REFERENCES os_schedules(id),
    generation integer NOT NULL CHECK(generation >= 0),
    kind text NOT NULL CHECK(kind IN ('late_start','lost_node','delivery','no_video','status_stale','blocked_source','failed','interrupted','missed')),
    destination text NOT NULL DEFAULT '' CHECK(destination='' OR destination ~ '^[A-Za-z0-9_-]{1,64}$'),
    opened timestamptz NOT NULL,
    closed timestamptz,
    resolution text CHECK(resolution IN ('recovered','replaced','ended')),
    acknowledged timestamptz,
    acknowledged_by bigint,
    FOREIGN KEY(team,acknowledged_by) REFERENCES os_members(team,id),
    CHECK((closed IS NULL)=(resolution IS NULL)),
    CHECK((acknowledged IS NULL)=(acknowledged_by IS NULL)),
    CHECK((destination<>'')=(kind IN ('delivery','no_video')))
);
CREATE UNIQUE INDEX os_alert_occurrence ON os_alerts(schedule,generation,kind,destination)
    WHERE closed IS NULL;
CREATE INDEX os_alert_loss ON os_alerts(schedule,generation) WHERE kind='lost_node';
CREATE INDEX os_alert_team ON os_alerts(team,id DESC);
CREATE INDEX os_alert_unread ON os_alerts(team,id DESC) WHERE acknowledged IS NULL;
CREATE INDEX os_alert_active ON os_alerts(team,id DESC) WHERE closed IS NULL;

CREATE FUNCTION os_watch_booking() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO os_alert_watch(schedule,starts) VALUES(NEW.id,NEW.starts);
    RETURN NEW;
END $$;
CREATE TRIGGER os_watch_new_booking AFTER INSERT ON os_schedules
    FOR EACH ROW EXECUTE FUNCTION os_watch_booking();
INSERT INTO os_alert_watch(schedule,starts,first_generation)
    SELECT id,starts,attempts FROM os_schedules WHERE state IN ('starting','sending','stopping')
        OR (state='queued' AND ends>extract(epoch FROM clock_timestamp()));
INSERT INTO os_schema(version) VALUES(25);
