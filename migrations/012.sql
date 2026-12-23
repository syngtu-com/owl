-- 仅保存普通图片的静态 PNG。索引和内容分离，同一邮箱的重复文件只计一次。
CREATE TABLE IF NOT EXISTS image_blobs (
    account TEXT NOT NULL,
    digest BLOB NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY(account,digest)
);
CREATE TABLE IF NOT EXISTS image_slots (
    account TEXT NOT NULL,
    mail TEXT NOT NULL,
    document BLOB NOT NULL,
    host TEXT NOT NULL,
    slot INTEGER NOT NULL,
    total INTEGER NOT NULL,
    asset BLOB,
    digest BLOB NOT NULL,
    created INTEGER NOT NULL,
    PRIMARY KEY(account,mail,host,slot)
);
CREATE INDEX IF NOT EXISTS image_resource ON image_slots(account,host,asset);
CREATE INDEX IF NOT EXISTS image_refs ON image_slots(account,digest);
CREATE INDEX IF NOT EXISTS image_age ON image_slots(created);
CREATE TRIGGER IF NOT EXISTS remove_image_content AFTER DELETE ON image_slots BEGIN
    DELETE FROM image_blobs WHERE account=OLD.account AND digest=OLD.digest AND NOT EXISTS
        (SELECT 1 FROM image_slots WHERE account=OLD.account AND digest=OLD.digest);
END;
CREATE TRIGGER IF NOT EXISTS remove_image_slots AFTER DELETE ON messages BEGIN
    DELETE FROM image_slots WHERE account=OLD.account AND mail=OLD.id;
END;
PRAGMA user_version=12;
