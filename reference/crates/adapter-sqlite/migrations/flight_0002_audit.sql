CREATE TABLE audit(
    sequence INTEGER PRIMARY KEY CHECK(sequence>=1),
    prev_hash BLOB NOT NULL CHECK(length(prev_hash)=32),
    entry_hash BLOB NOT NULL CHECK(length(entry_hash)=32),
    payload BLOB NOT NULL,
    mac BLOB NOT NULL CHECK(length(mac)=32)
) STRICT;
CREATE TABLE checkpoint(
    sequence INTEGER PRIMARY KEY,
    entry_hash BLOB NOT NULL CHECK(length(entry_hash)=32),
    mac BLOB NOT NULL CHECK(length(mac)=32)
) STRICT;
CREATE TRIGGER immutable_audit BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_audit BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_checkpoint BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_checkpoint BEFORE DELETE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER sealed_audit BEFORE INSERT ON audit WHEN EXISTS(SELECT 1 FROM checkpoint)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
