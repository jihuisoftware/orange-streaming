-- An in-place move preserves the frozen booking, its rates and retry key.
-- A separate clock revision detects even an A -> B -> A sequence.
ALTER TABLE os_schedules ADD COLUMN time_revision bigint NOT NULL DEFAULT 0 CHECK (time_revision >= 0);
CREATE INDEX os_calendar_by_id ON os_schedules(team,room,id DESC);
INSERT INTO os_schema(version) VALUES(26);
