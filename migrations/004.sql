-- 仅保存待执行的邮件引用。领取任务即移出队列，避免重启重放可能已计费的请求。
CREATE TABLE IF NOT EXISTS skill_queue (
    seq INTEGER PRIMARY KEY,
    account TEXT NOT NULL,
    mail_id TEXT NOT NULL,
    spam_only INTEGER NOT NULL,
    scope TEXT NOT NULL,
    UNIQUE(account, mail_id, spam_only)
);
CREATE TRIGGER IF NOT EXISTS drop_queued_mail AFTER DELETE ON messages
BEGIN
    DELETE FROM skill_queue WHERE account=OLD.account AND mail_id=OLD.id;
END;
PRAGMA user_version = 4;
