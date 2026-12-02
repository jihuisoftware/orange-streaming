ALTER TABLE os_routes ADD COLUMN canvases jsonb NOT NULL DEFAULT '[]';
CREATE UNLOGGED TABLE os_previews (
    schedule bigint NOT NULL REFERENCES os_schedules(id) ON DELETE CASCADE,
    generation integer NOT NULL,
    canvas text NOT NULL CHECK(canvas IN ('landscape','portrait')),
    wanted_until timestamptz NOT NULL,
    sample bigint CHECK(sample>=0),
    captured timestamptz,
    jpeg bytea CHECK(octet_length(jpeg) BETWEEN 1 AND 49152),
    PRIMARY KEY(schedule,generation,canvas)
);
CREATE INDEX os_previews_expiry ON os_previews(wanted_until);
INSERT INTO os_schema(version) VALUES(9);
