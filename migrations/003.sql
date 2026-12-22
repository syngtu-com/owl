CREATE TABLE IF NOT EXISTS todos (id TEXT PRIMARY KEY, payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS mail_analysis (
    account TEXT NOT NULL, mail_id TEXT NOT NULL, payload TEXT NOT NULL,
    PRIMARY KEY(account, mail_id)
);
PRAGMA user_version = 3;
