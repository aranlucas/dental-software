-- Thread membership is fixed. Reassigning an account to a new role or
-- deactivating it retires its membership even if the old role is restored.
CREATE TABLE chat_threads(
 id INTEGER PRIMARY KEY,
 title TEXT NOT NULL,
 created_at TEXT NOT NULL,
 creator_id INTEGER NOT NULL REFERENCES staff(id)
);
CREATE TABLE chat_members(
 thread_id INTEGER NOT NULL REFERENCES chat_threads(id),
 staff_id INTEGER NOT NULL REFERENCES staff(id),
 name TEXT NOT NULL,
 role TEXT NOT NULL,
 through_id INTEGER NOT NULL DEFAULT 0,
 archive_id INTEGER NOT NULL DEFAULT 0,
 retired INTEGER NOT NULL DEFAULT 0 CHECK(retired IN(0,1)),
 PRIMARY KEY(thread_id,staff_id)
);
CREATE INDEX chat_inbox ON chat_members(staff_id,retired,thread_id);
CREATE TRIGGER chat_retire AFTER UPDATE OF role,active ON staff
 WHEN NEW.active=0 OR NEW.role!=OLD.role
 BEGIN UPDATE chat_members SET retired=1 WHERE staff_id=NEW.id; END;
CREATE TABLE chat_messages(
 id INTEGER PRIMARY KEY,
 thread_id INTEGER NOT NULL,
 staff_id INTEGER NOT NULL,
 name TEXT NOT NULL,
 sent_at TEXT NOT NULL,
 body TEXT NOT NULL,
 reply_id INTEGER,
 request_id TEXT NOT NULL,
 fingerprint TEXT NOT NULL,
 UNIQUE(staff_id,request_id),
 UNIQUE(thread_id,id),
 FOREIGN KEY(thread_id,staff_id) REFERENCES chat_members(thread_id,staff_id),
 FOREIGN KEY(thread_id,reply_id) REFERENCES chat_messages(thread_id,id)
);
CREATE TRIGGER chat_messages_append BEFORE UPDATE ON chat_messages
 BEGIN SELECT RAISE(ABORT,'Sent messages are immutable'); END;
CREATE TRIGGER chat_messages_keep BEFORE DELETE ON chat_messages
 BEGIN SELECT RAISE(ABORT,'Sent messages are immutable'); END;
