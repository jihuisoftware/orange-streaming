-- Only a pending comment can occupy a slot. Defer uniqueness to the
-- transaction boundary so a single UPDATE can swap two adjacent ranks.
ALTER TABLE os_chat_sources ADD COLUMN shortlist_revision bigint NOT NULL DEFAULT 0
    CHECK (shortlist_revision >= 0);
ALTER TABLE os_chat_messages ADD COLUMN shortlist_rank smallint,
    ADD CONSTRAINT os_chat_pending_rank CHECK (
        shortlist_rank IS NULL OR (state='pending' AND shortlist_rank BETWEEN 1 AND 20)
    ),
    ADD CONSTRAINT os_chat_unique_rank UNIQUE (schedule,shortlist_rank)
        DEFERRABLE INITIALLY DEFERRED;
INSERT INTO os_schema(version) VALUES(21);
