-- No resource paths, link parameters, file names or QR payloads in these records.
CREATE TABLE content_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT,
    mail_id TEXT,
    payload TEXT NOT NULL
);
CREATE TABLE content_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT,
    mail_id TEXT,
    at INTEGER NOT NULL,
    kind TEXT NOT NULL,
    action TEXT NOT NULL
);
CREATE INDEX content_events_mail ON content_events(account, mail_id);
CREATE TRIGGER remove_content_state AFTER DELETE ON messages BEGIN
    DELETE FROM content_rules WHERE account=OLD.account AND mail_id=OLD.id;
    DELETE FROM content_events WHERE account=OLD.account AND mail_id=OLD.id;
END;
PRAGMA user_version = 10;
