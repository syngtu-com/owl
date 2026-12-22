-- 任务只保存邮箱和邮件引用。详情页通过引用读取当前主题，不复制邮件或凭据。
CREATE TABLE task_runs(
    id TEXT PRIMARY KEY, account TEXT NOT NULL, source TEXT NOT NULL,
    kind TEXT NOT NULL, label TEXT NOT NULL, state TEXT NOT NULL, detail TEXT NOT NULL,
    parent TEXT, updated INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE task_events(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, run TEXT NOT NULL, state TEXT NOT NULL,
    detail TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX task_timeline ON task_events(run,seq);
CREATE INDEX task_recent ON task_runs(updated);
CREATE TRIGGER task_first AFTER INSERT ON task_runs BEGIN
    INSERT INTO task_events(run,state,detail) VALUES(NEW.id,NEW.state,NEW.detail);
END;
CREATE TRIGGER task_change AFTER UPDATE OF state,detail ON task_runs BEGIN
    INSERT INTO task_events(run,state,detail) VALUES(NEW.id,NEW.state,NEW.detail);
    UPDATE task_runs SET updated=unixepoch() WHERE id=NEW.id;
END;
CREATE TRIGGER task_cleanup AFTER DELETE ON task_runs BEGIN
    DELETE FROM task_events WHERE run=OLD.id;
END;

ALTER TABLE skill_queue ADD COLUMN run TEXT;
UPDATE skill_queue SET run=lower(hex(randomblob(16)));
INSERT INTO task_runs(id,account,source,kind,label,state,detail)
    SELECT run,account,mail_id,'mail','收件规则','queued','等待处理' FROM skill_queue;
CREATE TRIGGER task_enqueue AFTER INSERT ON skill_queue BEGIN
    UPDATE skill_queue SET run=lower(hex(randomblob(16))) WHERE seq=NEW.seq;
    INSERT INTO task_runs(id,account,source,kind,label,state,detail)
        SELECT run,account,mail_id,'mail','收件规则','queued','等待处理' FROM skill_queue WHERE seq=NEW.seq;
END;
CREATE TRIGGER task_dequeue AFTER DELETE ON skill_queue BEGIN
    UPDATE task_runs SET state='cancelled',detail='队列已取消或权限已变化' WHERE id=OLD.run AND state='queued';
END;

ALTER TABLE provider_queue ADD COLUMN run TEXT;
ALTER TABLE provider_queue ADD COLUMN automatic INTEGER NOT NULL DEFAULT 0;
ALTER TABLE provider_queue ADD COLUMN requires_review INTEGER NOT NULL DEFAULT 0;
ALTER TABLE provider_queue ADD COLUMN expires INTEGER;
UPDATE provider_queue SET run=lower(hex(randomblob(16)));
CREATE UNIQUE INDEX provider_run ON provider_queue(run);
INSERT INTO task_runs(id,account,source,kind,label,state,detail)
    SELECT run,account,mail_id,'provider','服务商联动','queued','本机已完成，等待写回' FROM provider_queue;

UPDATE approvals SET payload=json_set(payload,'$.run',token);
INSERT INTO task_runs(id,account,source,kind,label,state,detail)
    SELECT token,account,source,kind,CASE kind WHEN 'mail' THEN '收件规则' ELSE '邮件报告' END,'waiting','等待确认' FROM approvals;
CREATE TRIGGER task_wait AFTER INSERT ON approvals BEGIN
    UPDATE task_runs SET state='waiting',detail=json_extract(NEW.payload,'$.requested')
        WHERE id=json_extract(NEW.payload,'$.run');
END;
CREATE TRIGGER task_invalid AFTER DELETE ON approvals BEGIN
    UPDATE task_runs SET state=CASE WHEN json_extract(OLD.payload,'$.expires')<=unixepoch() THEN 'expired' ELSE 'cancelled' END,
        detail='审批过期或目标、授权已改变' WHERE id=json_extract(OLD.payload,'$.run') AND state='waiting';
    DELETE FROM provider_queue WHERE run=json_extract(OLD.payload,'$.run')
        AND run IN (SELECT id FROM task_runs WHERE state IN ('cancelled','expired','rejected'));
END;
CREATE TRIGGER provider_cancel AFTER DELETE ON provider_queue BEGIN
    UPDATE task_runs SET state='cancelled',detail='联动已关闭、目标或权限已变化'
        WHERE id=OLD.run AND state IN ('queued','waiting','approved','failed');
    DELETE FROM approvals WHERE token=OLD.run;
END;
-- 旧邮件 JSON 可能缺少新增的默认字段或键顺序不同，仅比较审批实际依赖的字段。
DROP TRIGGER invalidate_mail_approval;
CREATE TRIGGER invalidate_mail_approval AFTER UPDATE OF payload ON messages
WHEN EXISTS(SELECT 1 FROM approvals WHERE account=OLD.account)
AND json_extract(OLD.payload,'$.folder','$.subject','$.from','$.to','$.cc','$.body','$.files','$.message_id','$.reply_to','$.time','$.name')
 IS NOT json_extract(NEW.payload,'$.folder','$.subject','$.from','$.to','$.cc','$.body','$.files','$.message_id','$.reply_to','$.time','$.name')
BEGIN
    DELETE FROM approvals WHERE account=OLD.account AND
      ((kind='mail' AND source=OLD.id) OR EXISTS
       (SELECT 1 FROM json_each(approvals.payload,'$.targets') WHERE value=OLD.id));
END;

-- 原信的关键内容变动使尚未提交的联动失效。阅读、星标等正常操作不影响其他请求。
CREATE TRIGGER provider_changed AFTER UPDATE OF payload ON messages
WHEN EXISTS(SELECT 1 FROM provider_queue WHERE account=OLD.account AND mail_id=OLD.id)
AND json_extract(OLD.payload,'$.subject','$.from','$.to','$.cc','$.body','$.files','$.message_id')
 IS NOT json_extract(NEW.payload,'$.subject','$.from','$.to','$.cc','$.body','$.files','$.message_id')
BEGIN
    DELETE FROM provider_queue WHERE account=OLD.account AND mail_id=OLD.id AND
        run IN (SELECT id FROM task_runs WHERE state NOT IN ('submitting','uncertain'));
END;
PRAGMA user_version = 8;
