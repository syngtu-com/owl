-- @author Andersen
-- 仅追踪新收取邮件。旧库没有原始 MIME，不能根据 Message-ID 推断同一封邮件。
-- unread 为 NULL 表示本机已自行更改已读标记，禁止后台覆盖。
CREATE TABLE IF NOT EXISTS sync_sources (
    account TEXT NOT NULL,
    mail_id TEXT NOT NULL,
    digest BLOB,
    unread INTEGER,
    read_only INTEGER NOT NULL,
    -- 位置版本独立于只读状态，跨两个只读目录或往返原目录同样递增。
    revision INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(account,mail_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS sync_digest ON sync_sources(account,digest) WHERE digest IS NOT NULL;
-- 后台刷新先提交新的服务器基线。其他路径修改已读标记，按本机用户的选择保留。
CREATE TRIGGER IF NOT EXISTS protect_sync_source AFTER UPDATE OF payload ON messages
WHEN EXISTS(SELECT 1 FROM sync_sources WHERE account=NEW.account AND mail_id=NEW.id)
BEGIN
    SELECT RAISE(ABORT,'邮件位置已变化，请刷新后重试') FROM sync_sources
        WHERE account=NEW.account AND mail_id=NEW.id
        AND (read_only<>coalesce(json_extract(NEW.payload,'$.server_read_only'),0)
            OR revision<>coalesce(json_extract(NEW.payload,'$.server_revision'),0));
    UPDATE sync_sources SET unread=NULL WHERE account=NEW.account AND mail_id=NEW.id
        AND unread<>json_extract(NEW.payload,'$.unread');
END;
CREATE TRIGGER IF NOT EXISTS drop_sync_source AFTER DELETE ON messages BEGIN
    DELETE FROM sync_sources WHERE account=OLD.account AND mail_id=OLD.id;
END;
-- 仅保存从垃圾邮件移入已删除的投影键，列表滚动不加载正文。旧投影按原有分页批次补齐。
CREATE TABLE IF NOT EXISTS trashed_junk(uid INTEGER PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS forget_trashed_junk AFTER DELETE ON mail_cards BEGIN
    DELETE FROM trashed_junk WHERE uid=OLD.uid;
END;
INSERT OR IGNORE INTO mail_delta SELECT account,id FROM mail_cards WHERE folder='Trash';
DELETE FROM mail_cards WHERE folder='Trash';
PRAGMA user_version=16;
