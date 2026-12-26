-- Only new replacement generations have a known list of intended outputs.
-- No route addresses, credentials or receiver samples are retained.
ALTER TABLE os_playout_runs ADD COLUMN closed_at timestamptz;
ALTER TABLE os_control_status ADD COLUMN received_at timestamptz;
ALTER TABLE os_viewer_checks ADD COLUMN recognition jsonb;
CREATE INDEX os_recovery_first ON os_viewer_checks
    (schedule,generation,(data->>'destination'),(data->>'receiver'),seq)
    WHERE recognition IS NOT NULL;

CREATE TABLE os_recovery_targets(
    schedule bigint NOT NULL, generation integer NOT NULL CHECK(generation>1),
    destination text NOT NULL, canvas text NOT NULL CHECK(canvas IN ('landscape','portrait')),
    loopback boolean NOT NULL, first_video_at timestamptz,
    PRIMARY KEY(schedule,generation,destination),
    FOREIGN KEY(schedule,generation) REFERENCES os_playout_runs(schedule,generation)
);

-- Record the first status that reports a completed video write on this
-- connection. Do not rely on aggregate bytes, audio or a prior connection.
CREATE FUNCTION os_record_recovery_video() RETURNS trigger LANGUAGE plpgsql AS $body$
BEGIN
    UPDATE os_recovery_targets t SET first_video_at=NEW.received_at
    WHERE t.schedule=NEW.schedule AND t.generation=NEW.generation AND t.first_video_at IS NULL
      AND EXISTS (SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(NEW.value->'delivery')='array' THEN NEW.value->'delivery' END) d
        WHERE d->>'destination'=t.destination AND d->>'state'='sending'
          AND jsonb_typeof(d->'connection')='number' AND d->'connection'>'0'::jsonb
          AND jsonb_typeof(d->'video_age_ms')='number' AND d->'video_age_ms'>='0'::jsonb);
    RETURN NEW;
END $body$;
CREATE TRIGGER os_recovery_video AFTER INSERT OR UPDATE ON os_control_status
    FOR EACH ROW WHEN (NEW.generation>1 AND NEW.received_at IS NOT NULL)
    EXECUTE FUNCTION os_record_recovery_video();

INSERT INTO os_schema(version) VALUES(20);
