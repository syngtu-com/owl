-- 可复用正文独立于邮件缓存。空 owner 表示跨邮箱共用模板，签名按邮箱绑定。
CREATE TABLE IF NOT EXISTS stationery (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    subject TEXT NOT NULL,
    nodes TEXT NOT NULL,
    UNIQUE(owner,name)
);
CREATE TABLE IF NOT EXISTS stationery_images (
    entry INTEGER NOT NULL,
    pos INTEGER NOT NULL,
    name TEXT NOT NULL,
    content BLOB NOT NULL,
    PRIMARY KEY(entry,pos)
);
CREATE TRIGGER IF NOT EXISTS remove_stationery_images AFTER DELETE ON stationery BEGIN
    DELETE FROM stationery_images WHERE entry=OLD.id;
END;
PRAGMA user_version=11;
