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
CREATE TRIGGER immutable_session BEFORE UPDATE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_session BEFORE DELETE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_action BEFORE UPDATE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_action BEFORE DELETE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER sealed_actions BEFORE INSERT ON actions WHEN EXISTS(SELECT 1 FROM seal)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
CREATE TRIGGER immutable_seal BEFORE UPDATE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_seal BEFORE DELETE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
