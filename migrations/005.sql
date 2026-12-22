-- 每个来源的每种工作流至多提交一次结果。定时报告的来源为本地日历日期。
CREATE TABLE IF NOT EXISTS workflow_runs (
    account TEXT NOT NULL,
    source TEXT NOT NULL,
    action TEXT NOT NULL,
    result_id TEXT,
    PRIMARY KEY(account,source,action)
);
PRAGMA user_version = 5;
