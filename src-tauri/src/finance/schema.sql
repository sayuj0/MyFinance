ALTER TABLE accounts ADD COLUMN category TEXT NOT NULL DEFAULT 'other';

CREATE TABLE income_profiles (
    id TEXT PRIMARY KEY,
    details TEXT NOT NULL
) STRICT;
CREATE TABLE finance_preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    active_income TEXT REFERENCES income_profiles(id) ON DELETE SET NULL,
    discretionary_minor INTEGER NOT NULL DEFAULT 0 CHECK (discretionary_minor BETWEEN 0 AND 9007199254740991)
) STRICT;
INSERT INTO finance_preferences (id) VALUES (1);
CREATE TABLE recurring_expenses (
    id TEXT PRIMARY KEY,
    details TEXT NOT NULL
) STRICT;
CREATE TABLE loans (
    id TEXT PRIMARY KEY,
    details TEXT NOT NULL,
    account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL
) STRICT;
CREATE TABLE net_worth_recorded_sources (
    captured_on TEXT PRIMARY KEY REFERENCES net_worth_snapshots(captured_on) ON DELETE CASCADE,
    estimated INTEGER NOT NULL CHECK (estimated IN (0, 1))
) STRICT;
