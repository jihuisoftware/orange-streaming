-- Replace the two checks that enumerate alert kinds. PostgreSQL supplies
-- names for the original inline checks. Identify them by the exact set of
-- referenced columns and fail the upgrade on a missing or ambiguous match.
DO $$
DECLARE
    kind_col smallint;
    slot_col smallint;
    kind_check name;
    lane_check name;
BEGIN
    SELECT attnum INTO STRICT kind_col FROM pg_catalog.pg_attribute
        WHERE attrelid='os_alerts'::regclass AND attname='kind' AND NOT attisdropped;
    SELECT attnum INTO STRICT slot_col FROM pg_catalog.pg_attribute
        WHERE attrelid='os_alerts'::regclass AND attname='destination' AND NOT attisdropped;
    SELECT conname INTO STRICT kind_check FROM pg_catalog.pg_constraint
        WHERE conrelid='os_alerts'::regclass AND contype='c' AND conkey=ARRAY[kind_col];
    SELECT conname INTO STRICT lane_check FROM pg_catalog.pg_constraint
        WHERE conrelid='os_alerts'::regclass AND contype='c'
        AND cardinality(conkey)=2 AND conkey @> ARRAY[kind_col,slot_col];
    EXECUTE format('ALTER TABLE os_alerts DROP CONSTRAINT %I, DROP CONSTRAINT %I',
                   kind_check,lane_check);
END $$;

ALTER TABLE os_alerts
    ADD CONSTRAINT os_alert_kind_v27 CHECK(kind IN
        ('late_start','lost_node','delivery','no_video','no_audio','status_stale',
         'blocked_source','failed','interrupted','missed')),
    ADD CONSTRAINT os_alert_lane_v27 CHECK((destination<>'')=(kind IN ('delivery','no_video','no_audio')));

INSERT INTO os_schema(version) VALUES(27);
