-- 保留工作流完成标记，清除产物不会导致再次调用模型。
CREATE TABLE IF NOT EXISTS ai_results (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT NOT NULL,
    id TEXT NOT NULL,
    mail_id TEXT,
    kind TEXT NOT NULL,
    created INTEGER NOT NULL,
    payload TEXT NOT NULL,
    UNIQUE(account,id)
);
CREATE INDEX IF NOT EXISTS ai_results_source ON ai_results(account,mail_id,seq DESC);
PRAGMA user_version = 13;
