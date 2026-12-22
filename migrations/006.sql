-- 操作只引用本地邮件，不存储凭据和正文。UID 在服务端文件夹移动后会变化。
CREATE TABLE IF NOT EXISTS provider_queue (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT NOT NULL,
    mail_id TEXT NOT NULL,
    operation TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS provider_mail_order ON provider_queue(account,mail_id,seq);
CREATE TABLE IF NOT EXISTS provider_locations (
    account TEXT NOT NULL,
    mail_id TEXT NOT NULL,
    download_id TEXT NOT NULL,
    location TEXT NOT NULL,
    PRIMARY KEY(account,mail_id)
);
CREATE INDEX IF NOT EXISTS provider_downloads ON provider_locations(account,download_id);
CREATE TRIGGER IF NOT EXISTS drop_provider_state AFTER DELETE ON messages
BEGIN
    DELETE FROM provider_queue WHERE account=OLD.account AND mail_id=OLD.id;
    DELETE FROM provider_locations WHERE account=OLD.account AND mail_id=OLD.id;
END;
PRAGMA user_version = 6;
