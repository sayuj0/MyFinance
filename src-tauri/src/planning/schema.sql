CREATE TABLE planning_records (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('goal','trip','allocation','purchase','scenario','tax','milestone','marketAlert')),
    details TEXT NOT NULL
) STRICT;
CREATE INDEX planning_by_kind ON planning_records(kind);
CREATE TABLE planning_preferences (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    desktop_alerts INTEGER NOT NULL DEFAULT 0 CHECK(desktop_alerts IN (0, 1))
) STRICT;
INSERT INTO planning_preferences (id) VALUES (1);
CREATE TABLE planning_seen (
    id TEXT PRIMARY KEY,
    seen_on TEXT NOT NULL CHECK(length(seen_on) = 10 AND date(seen_on) IS seen_on)
) STRICT;
CREATE TABLE planning_delivered (
    id TEXT PRIMARY KEY,
    delivered_on TEXT NOT NULL CHECK(length(delivered_on) = 10 AND date(delivered_on) IS delivered_on)
) STRICT;
