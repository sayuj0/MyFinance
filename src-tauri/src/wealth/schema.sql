CREATE TABLE investment_entries (
    sequence INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    account_id TEXT REFERENCES accounts(id),
    occurred_on TEXT NOT NULL CHECK (length(occurred_on) = 10 AND date(occurred_on) IS occurred_on),
    details TEXT NOT NULL
) STRICT;
CREATE INDEX investment_by_date ON investment_entries(occurred_on, sequence);
CREATE TABLE investment_account_modes (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE
) STRICT;
CREATE TABLE investment_manual_prices (
    symbol TEXT NOT NULL,
    session_date TEXT NOT NULL CHECK (length(session_date) = 10 AND date(session_date) IS session_date),
    dollar_micros INTEGER NOT NULL CHECK (dollar_micros BETWEEN 1 AND 9007199254740991),
    PRIMARY KEY (symbol, session_date)
) STRICT;
CREATE TABLE investment_watchlist (symbol TEXT PRIMARY KEY) STRICT;
CREATE TABLE investment_exposure (symbol TEXT PRIMARY KEY, details TEXT NOT NULL) STRICT;
CREATE TABLE investment_preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    benchmark TEXT NOT NULL
) STRICT;
INSERT INTO investment_preferences VALUES (1, 'VOO');
INSERT INTO investment_watchlist VALUES ('VOO');
CREATE TABLE retirement_plans (
    account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    details TEXT NOT NULL
) STRICT;
