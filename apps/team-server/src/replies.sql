-- One short-lived review per scheduled programme. The question stays
-- in its existing moderation row and remains subject to normal expiry.
CREATE TABLE os_chat_reply_drafts(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    schedule bigint NOT NULL UNIQUE REFERENCES os_chat_sources(schedule) ON DELETE CASCADE,
    generation integer NOT NULL,
    comment bigint NOT NULL UNIQUE REFERENCES os_chat_messages(id) ON DELETE CASCADE,
    author bigint NOT NULL REFERENCES os_members(id),
    scene_revision text NOT NULL,
    body text NOT NULL CHECK(char_length(body) BETWEEN 1 AND 2000),
    expires timestamptz NOT NULL
);
CREATE FUNCTION os_drop_chat_reply() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM os_chat_reply_drafts WHERE schedule=NEW.schedule AND comment=NEW.id;
    RETURN NEW;
END
$$;
CREATE TRIGGER os_expire_chat_reply AFTER UPDATE OF state ON os_chat_messages
    FOR EACH ROW WHEN (OLD.state='pending' AND NEW.state!='pending')
    EXECUTE FUNCTION os_drop_chat_reply();

ALTER TABLE os_live_cues
    ADD COLUMN reply_draft bigint UNIQUE,
    ADD COLUMN reply_author bigint REFERENCES os_members(id),
    ADD COLUMN reply_finished boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT os_reply_metadata CHECK(
        (kind='comment_reply' AND reply_draft IS NOT NULL AND reply_author IS NOT NULL)
        OR (kind!='comment_reply' AND reply_draft IS NULL AND reply_author IS NULL AND NOT reply_finished)
    );
-- Both a fresh sender and a compatible, uncovered presenter must be
-- present before a review can be opened or approved.
CREATE VIEW os_chat_reply_channels AS
SELECT s.id AS schedule, s.attempts AS generation, s.team,
       (coalesce(c.value->>'state','idle') IN ('idle','finished','cancelled','failed','expired','rejected')
        AND NOT EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=s.id AND q.generation=s.attempts
         AND q.state IN ('claimed','queued') AND q.kind!='programme')) AS can_approve,
       coalesce(c.value->'scene_control'->>'revision','') AS scene_revision
FROM os_schedules s JOIN os_chat_sources a ON a.schedule=s.id
JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
WHERE s.state='sending' AND s.ends>extract(epoch FROM clock_timestamp())
  AND os_publisher_live(s.heartbeat,s.granted_at)
  AND a.state IN ('live','waiting','retry','paused')
  AND c.value @> '{"team_replies":true}'
  AND coalesce(c.value->'scene_control'->>'backup','false')='false'
  AND coalesce(c.value->'scene_control'->>'pending','false')='false';

CREATE VIEW os_reviewable_chat_replies AS
SELECT d.* FROM os_chat_reply_drafts d
JOIN os_chat_reply_channels a USING(schedule,generation,scene_revision)
JOIN os_chat_messages m ON m.schedule=d.schedule AND m.id=d.comment
JOIN os_members w ON w.id=d.author AND w.team=a.team
WHERE d.expires>clock_timestamp() AND m.state='pending'
  AND m.posted>=clock_timestamp()-interval '10 minutes'
  AND w.active AND w.role IN ('admin','operator');
INSERT INTO os_schema(version) VALUES(22);
