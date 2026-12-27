-- A withdrawal alone does not establish that the encoder stopped the
-- selected turn. Keep positive, scoped block acknowledgements separately.
ALTER TABLE os_live_cues ADD COLUMN answer_silence jsonb
    CHECK (answer_silence IS NULL OR
        (answer_withdrawn AND answer_progress->>'stage'='cancelled'
        AND (answer_number IS NOT NULL OR kind='comment_reply')));

CREATE VIEW os_withdrawable_answers AS
SELECT q.schedule, q.generation, q.id AS receipt, m.id AS comment
FROM os_live_cues q JOIN os_schedules s ON s.id=q.schedule AND s.attempts=q.generation
JOIN os_chat_messages m ON m.schedule=q.schedule AND m.cue=q.id
LEFT JOIN os_control_status c ON c.schedule=q.schedule AND c.generation=q.generation
WHERE s.state='sending' AND s.ends>extract(epoch FROM clock_timestamp())
    AND m.state='selected' AND NOT q.answer_withdrawn AND NOT q.reply_finished
    AND (q.state='queued' OR
        (c.value @> '{"withdrawal_version":1}' AND q.state IN ('claimed','accepted','unconfirmed')
         AND coalesce(q.answer_progress->>'stage','') NOT IN
          ('finished','expired','failed','cancelled','rejected')));
INSERT INTO os_schema(version) VALUES(24);
