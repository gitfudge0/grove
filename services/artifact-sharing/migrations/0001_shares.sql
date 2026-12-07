CREATE TABLE publishers (owner TEXT PRIMARY KEY, suspended INTEGER NOT NULL DEFAULT 0);
CREATE TABLE shares (
    id TEXT PRIMARY KEY, owner TEXT NOT NULL REFERENCES publishers(owner),
    request_key TEXT NOT NULL, publication_id TEXT NOT NULL, digest TEXT NOT NULL,
    title TEXT NOT NULL, bytes INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending','active','revoked')),
    created INTEGER NOT NULL, cleaned INTEGER NOT NULL DEFAULT 0,
    UNIQUE(owner,request_key)
);
CREATE INDEX shares_quota ON shares(owner,state);
CREATE INDEX shares_cleanup ON shares(state,cleaned,created);
CREATE TABLE reports (share_id TEXT PRIMARY KEY REFERENCES shares(id), created INTEGER NOT NULL);
CREATE TABLE audit (action TEXT NOT NULL, share_id TEXT NOT NULL, created INTEGER NOT NULL);
CREATE TABLE upload_windows (owner TEXT PRIMARY KEY REFERENCES publishers(owner), hour INTEGER NOT NULL, total INTEGER NOT NULL);
