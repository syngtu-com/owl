-- @author Andersen
-- 仅保存列表投影，复用已过滤的摘要。旧库和新增邮件按双键分批补齐，不改原信。
CREATE TABLE IF NOT EXISTS mail_cards(
    uid INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT NOT NULL, id TEXT NOT NULL, folder TEXT NOT NULL, stamp INTEGER NOT NULL,
    unread INTEGER NOT NULL, starred INTEGER NOT NULL, files INTEGER NOT NULL,
    review INTEGER NOT NULL, restricted INTEGER NOT NULL, awaiting INTEGER NOT NULL,
    title TEXT NOT NULL, sender TEXT NOT NULL, snippet TEXT NOT NULL,
    UNIQUE(account,id)
);
-- 角标只关注邮件变更，临时分页及检索不能触发全库未读重算。
CREATE INDEX IF NOT EXISTS card_unread ON mail_cards(account) WHERE unread=1 AND folder NOT IN ('Spam','Trash');
CREATE TABLE IF NOT EXISTS mail_revision(singleton INTEGER PRIMARY KEY CHECK(singleton=1), version INTEGER NOT NULL);
INSERT OR IGNORE INTO mail_revision VALUES(1,0);
CREATE TABLE IF NOT EXISTS mail_delta(account TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(account,id)) WITHOUT ROWID;
INSERT OR IGNORE INTO mail_delta SELECT account,id FROM messages;
CREATE TRIGGER IF NOT EXISTS card_insert AFTER INSERT ON messages BEGIN
    UPDATE mail_revision SET version=version+1;
    DELETE FROM mail_cards WHERE account=new.account AND id=new.id;
    INSERT OR IGNORE INTO mail_delta VALUES(new.account,new.id);
END;
CREATE TRIGGER IF NOT EXISTS card_update AFTER UPDATE ON messages BEGIN
    UPDATE mail_revision SET version=version+1;
    DELETE FROM mail_cards WHERE account=old.account AND id=old.id;
    DELETE FROM mail_delta WHERE account=old.account AND id=old.id;
    INSERT OR IGNORE INTO mail_delta VALUES(new.account,new.id);
END;
CREATE TRIGGER IF NOT EXISTS card_delete AFTER DELETE ON messages BEGIN
    UPDATE mail_revision SET version=version+1;
    DELETE FROM mail_cards WHERE account=old.account AND id=old.id;
    DELETE FROM mail_delta WHERE account=old.account AND id=old.id;
END;
PRAGMA user_version=14;
