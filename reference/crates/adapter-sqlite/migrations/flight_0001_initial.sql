CREATE TABLE session(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    active_slots BLOB NOT NULL CHECK(length(active_slots)=8),
    lease_ns BLOB NOT NULL CHECK(length(lease_ns)=8),
    armed_at BLOB NOT NULL CHECK(length(armed_at)=8)
) STRICT;
CREATE TABLE actions(
    sequence INTEGER PRIMARY KEY,
    payload BLOB NOT NULL CHECK(length(payload) BETWEEN 9 AND 53)
) STRICT;
CREATE TABLE seal(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    state BLOB NOT NULL CHECK(length(state) BETWEEN 15 AND 4294967295)
) STRICT;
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
CREATE TRIGGER immutable_session BEFORE UPDATE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_session BEFORE DELETE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_action BEFORE UPDATE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_action BEFORE DELETE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER sealed_actions BEFORE INSERT ON actions WHEN EXISTS(SELECT 1 FROM seal)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
CREATE TRIGGER immutable_seal BEFORE UPDATE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_seal BEFORE DELETE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_audit BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_audit BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_checkpoint BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_checkpoint BEFORE DELETE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER sealed_audit BEFORE INSERT ON audit WHEN EXISTS(SELECT 1 FROM seal)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
CREATE TRIGGER sealed_checkpoint BEFORE INSERT ON checkpoint WHEN EXISTS(SELECT 1 FROM seal)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
