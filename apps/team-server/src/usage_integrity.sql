-- Historical runs have no evidence of a telemetry check. Preserve NULL
-- rather than retroactively claiming that zero readings were rejected.
ALTER TABLE os_playout_runs
    ADD COLUMN usage_rejected bigint CHECK (usage_rejected >= 0),
    ADD COLUMN usage_issue text CHECK (usage_issue IN
        ('malformed','destinations','invalid_count','after_seal','stale_sequence','counter_regression','sequence_conflict')),
    ADD CONSTRAINT usage_issue_count CHECK ((coalesce(usage_rejected,0)>0)=(usage_issue IS NOT NULL));

CREATE VIEW os_checked_bill_lines AS
SELECT l.*,
       coalesce((SELECT sum(r.usage_rejected) FROM os_playout_runs r WHERE r.schedule=l.show),0)::bigint AS rejected
FROM os_bill_lines l;

INSERT INTO os_schema(version) VALUES(14);
