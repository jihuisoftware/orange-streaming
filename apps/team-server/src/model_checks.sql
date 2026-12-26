-- Only explicitly advertised model tags are checked. The local model
-- inventory and service response never leave the worker.
CREATE TABLE os_node_model_checks(
    route bigint NOT NULL, node bigint NOT NULL, runner text NOT NULL,
    checked_at bigint NOT NULL,
    requested text[] NOT NULL CHECK (cardinality(requested) BETWEEN 1 AND 32),
    installed text[] CHECK (installed <@ requested),
    PRIMARY KEY(route,node,runner),
    FOREIGN KEY(route,node,runner) REFERENCES os_node_workers(route,node,runner) ON DELETE CASCADE
);
INSERT INTO os_schema(version) VALUES(17);
