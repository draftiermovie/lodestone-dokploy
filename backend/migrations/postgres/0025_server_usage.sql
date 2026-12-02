-- CPU and memory of running servers, sampled every 30 seconds by the API
-- (see src/usage.rs) and kept for a day, for the Usage graphs.
CREATE TABLE IF NOT EXISTS server_usage (
    server_id          BIGINT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    sampled_at         BIGINT NOT NULL,
    cpu_percent        DOUBLE PRECISION NOT NULL,
    memory_bytes       BIGINT NOT NULL,
    memory_limit_bytes BIGINT NOT NULL,
    PRIMARY KEY (server_id, sampled_at)
);

CREATE INDEX IF NOT EXISTS idx_server_usage_sampled_at ON server_usage(sampled_at);
