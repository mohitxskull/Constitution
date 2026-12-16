CREATE TABLE IF NOT EXISTS schema_migrations(
    version INTEGER PRIMARY KEY CHECK(version >= 1),
    checksum BLOB NOT NULL CHECK(length(checksum)=32)
) STRICT;
CREATE TRIGGER IF NOT EXISTS immutable_migration BEFORE UPDATE ON schema_migrations
    BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER IF NOT EXISTS retain_migration BEFORE DELETE ON schema_migrations
    BEGIN SELECT RAISE(ABORT,'immutable'); END;
