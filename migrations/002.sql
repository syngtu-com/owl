-- 对话目录和逐轮消息分开存放。打开助手只需载入当前会话的消息。
CREATE TABLE IF NOT EXISTS ai_chats (
    id TEXT PRIMARY KEY,
    metadata TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ai_turns (
    chat TEXT NOT NULL,
    position INTEGER NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY(chat, position)
);
PRAGMA user_version = 2;
