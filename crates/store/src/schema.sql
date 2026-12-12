CREATE TABLE rooms (
 room BLOB PRIMARY KEY NOT NULL CHECK(length(room)=16),
 name TEXT NOT NULL, expires INTEGER NOT NULL,
 n INTEGER NOT NULL DEFAULT 0, bytes INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE channels (
 room BLOB NOT NULL REFERENCES rooms ON DELETE CASCADE,
 channel BLOB NOT NULL CHECK(length(channel)=16),
 name TEXT NOT NULL, PRIMARY KEY(room,channel)
) STRICT;
CREATE TABLE messages (
 id INTEGER PRIMARY KEY,
 room BLOB NOT NULL, channel BLOB NOT NULL,
 event BLOB NOT NULL CHECK(length(event)=16),
 author BLOB NOT NULL CHECK(length(author)=16),
 seq INTEGER NOT NULL, lamport INTEGER NOT NULL,
 body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 32768),
 wire BLOB NOT NULL CHECK(length(wire) BETWEEN 1 AND 65536),
 UNIQUE(room,event), UNIQUE(room,author,seq),
 FOREIGN KEY(room,channel) REFERENCES channels ON DELETE CASCADE
) STRICT;
CREATE INDEX timeline ON messages(room,channel,lamport,author,event);
CREATE VIRTUAL TABLE lookup USING fts5(body, content='messages', content_rowid='id');
CREATE TABLE deliveries (
 room BLOB NOT NULL, peer BLOB NOT NULL CHECK(length(peer)=16),
 event BLOB NOT NULL, PRIMARY KEY(room,peer,event),
 FOREIGN KEY(room,event) REFERENCES messages(room,event) ON DELETE CASCADE
) STRICT;
CREATE INDEX by_event ON deliveries(room,event);
PRAGMA user_version=1;
