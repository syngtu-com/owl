-- 待确认步骤只保存引用及决策上下文。每封邮件至多一个等待点。
CREATE TABLE approvals (
    token TEXT PRIMARY KEY, account TEXT NOT NULL, source TEXT NOT NULL,
    kind TEXT NOT NULL, payload TEXT NOT NULL, UNIQUE(account,source,kind)
);
CREATE TRIGGER cancel_mail_approval AFTER DELETE ON messages
BEGIN
    DELETE FROM approvals WHERE account=OLD.account AND
      ((kind='mail' AND source=OLD.id) OR EXISTS
       (SELECT 1 FROM json_each(approvals.payload,'$.targets') WHERE value=OLD.id));
END;
CREATE TRIGGER invalidate_mail_approval AFTER UPDATE OF payload ON messages
WHEN json_remove(OLD.payload,'$.unread','$.starred') IS NOT json_remove(NEW.payload,'$.unread','$.starred')
BEGIN
    DELETE FROM approvals WHERE account=OLD.account AND
      ((kind='mail' AND source=OLD.id) OR EXISTS
       (SELECT 1 FROM json_each(approvals.payload,'$.targets') WHERE value=OLD.id));
END;
PRAGMA user_version = 7;
