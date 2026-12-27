-- Retain local identifiers and media acknowledgements on the generation
-- that owns the command. There is no foreign key back to transient chat.
ALTER TABLE os_live_cues
    ADD COLUMN answer_number bigint,
    ADD COLUMN answer_selected_at timestamptz,
    ADD COLUMN answer_withdrawn boolean NOT NULL DEFAULT false,
    ADD COLUMN answer_progress jsonb,
    ADD COLUMN review_turn bigint,
    ADD COLUMN review_approved boolean;

-- Only still-linked messages can be identified on older installations.
-- Do not infer an audience selection from an ordinary model prompt.
UPDATE os_live_cues q SET answer_number=m.id,answer_withdrawn=(m.state='removed')
    FROM os_chat_messages m WHERE m.schedule=q.schedule AND m.cue=q.id
    AND q.kind IN ('ask','comment_reply');
CREATE INDEX os_answer_page ON os_live_cues(schedule,generation,id DESC)
    WHERE answer_number IS NOT NULL OR kind='comment_reply';
CREATE INDEX os_answer_reviews ON os_live_cues(schedule,generation,review_turn,id)
    WHERE review_turn IS NOT NULL;
CREATE INDEX os_answer_turn ON os_live_cues(schedule,generation,((answer_progress->>'turn')::bigint))
    WHERE answer_progress IS NOT NULL;

CREATE FUNCTION os_track_answer_link() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.state='selected' AND OLD.cue IS NULL AND NEW.cue IS NOT NULL THEN
        UPDATE os_live_cues SET answer_number=NEW.id, answer_selected_at=clock_timestamp()
            WHERE id=NEW.cue AND schedule=NEW.schedule AND kind IN ('ask','comment_reply');
    ELSIF NEW.state='removed' AND OLD.cue IS NOT NULL THEN
        UPDATE os_live_cues SET answer_withdrawn=true
            WHERE id=OLD.cue AND schedule=OLD.schedule;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER os_answer_link AFTER UPDATE OF state,cue ON os_chat_messages
    FOR EACH ROW WHEN (OLD.cue IS NOT NULL OR NEW.cue IS NOT NULL)
    EXECUTE FUNCTION os_track_answer_link();
INSERT INTO os_schema(version) VALUES(23);
