-- Legacy local-only rooms have no trust anchor. A populated legacy room
-- cannot be retrofitted with an unrelated identity or shared with a peer.
ALTER TABLE rooms ADD COLUMN roster BLOB CHECK(length(roster) BETWEEN 1 AND 4096);
ALTER TABLE rooms ADD COLUMN owner_id BLOB CHECK(length(owner_id)=16);
ALTER TABLE rooms ADD COLUMN owner_key BLOB CHECK(length(owner_key)=32);
ALTER TABLE rooms ADD COLUMN roster_epoch INTEGER CHECK(roster_epoch>0);
ALTER TABLE rooms ADD COLUMN roster_clock INTEGER CHECK(roster_clock>=0);
CREATE TABLE local_previews (room BLOB PRIMARY KEY NOT NULL REFERENCES rooms ON DELETE CASCADE) STRICT;
CREATE TABLE redeemed_invites (
    room BLOB NOT NULL REFERENCES rooms ON DELETE CASCADE,
    tag BLOB NOT NULL CHECK(length(tag)=32),
    PRIMARY KEY(room,tag)
) STRICT;
PRAGMA user_version=2;
