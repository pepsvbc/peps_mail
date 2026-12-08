CREATE TABLE login_ips (
    ip TEXT PRIMARY KEY,
    client_ip TEXT NOT NULL,
    peer_ip TEXT NOT NULL DEFAULT '',
    country TEXT,
    region TEXT,
    city TEXT,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0,
    successes INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    limited INTEGER NOT NULL DEFAULT 0,
    banned_attempts INTEGER NOT NULL DEFAULT 0,
    last_outcome TEXT,
    last_status INTEGER,
    tat_ms INTEGER NOT NULL DEFAULT 0,
    ban_until INTEGER,
    ban_reason TEXT NOT NULL DEFAULT '',
    banned_by TEXT,
    banned_at INTEGER
);
CREATE INDEX login_ips_last_seen ON login_ips(last_seen);
