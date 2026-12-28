-- @author Andersen
-- 只保存过滤后的状态与计数。更新原信会删除对应卡片，资源存在性留到首次查看时计算。
CREATE TABLE IF NOT EXISTS mail_facts(
 uid INTEGER PRIMARY KEY, checked INTEGER NOT NULL, released INTEGER NOT NULL,
 images INTEGER NOT NULL, qr INTEGER NOT NULL, scored INTEGER NOT NULL,
 history TEXT, resources INTEGER
);
CREATE INDEX IF NOT EXISTS pending_inventory ON mail_facts(uid) WHERE resources IS NULL;
CREATE TRIGGER IF NOT EXISTS forget_facts AFTER DELETE ON mail_cards BEGIN
 DELETE FROM mail_facts WHERE uid=old.uid;
END;
-- 仅已使用过分页的旧开发库有卡片，下一次按可见范围分批补齐。
INSERT OR IGNORE INTO mail_delta SELECT account,id FROM mail_cards WHERE uid NOT IN (SELECT uid FROM mail_facts);
CREATE TABLE IF NOT EXISTS report_cards(seq INTEGER PRIMARY KEY, header TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS forget_report AFTER DELETE ON ai_results BEGIN
 DELETE FROM report_cards WHERE seq=old.seq;
END;
CREATE TRIGGER IF NOT EXISTS refresh_report AFTER UPDATE ON ai_results BEGIN
 DELETE FROM report_cards WHERE seq=old.seq;
END;
CREATE INDEX IF NOT EXISTS report_index ON ai_results(account,created DESC,seq DESC) WHERE mail_id IS NULL;
PRAGMA user_version=15;
