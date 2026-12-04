CREATE TABLE assistant_audit (
    id TEXT PRIMARY KEY,
    applied_at TEXT NOT NULL,
    undone_at TEXT,
    changes TEXT NOT NULL,
    before_hash TEXT NOT NULL,
    after_hash TEXT NOT NULL,
    impact TEXT NOT NULL
) STRICT;

CREATE TABLE assistant_denied_scopes (scope TEXT PRIMARY KEY) STRICT;
