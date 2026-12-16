//! `[INV-FLIGHT-01..03]` Exact action round-trip, append-only rows, keyed audit
//! chain and sealed reads.

use std::path::Path;

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_ports::{InboundEvent, PortErrorKind};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, params};
use sha2::{Digest as _, Sha256};

use crate::schema::{
    FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS, FLIGHT_SCHEMA, INTENT_APPLICATION_ID,
    INTENT_MIGRATIONS, MIGRATION_LEDGER,
};

use super::audit::ENTRY_DOMAIN;
use super::codec::{decode_action, encode_action};
use super::{AuditKey, FlightAction, FlightConfig, FlightLog};

const IMMUTABLE_AUDIT: &str = "CREATE TRIGGER immutable_audit BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;";
const RETAIN_AUDIT: &str = "CREATE TRIGGER retain_audit BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;";
const IMMUTABLE_CHECKPOINT: &str = "CREATE TRIGGER immutable_checkpoint BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;";
const RETAIN_CHECKPOINT: &str = "CREATE TRIGGER retain_checkpoint BEFORE DELETE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;";

fn config() -> FlightConfig {
    FlightConfig::try_new(4, 10, MonotonicNanos::new(1)).expect("bounds")
}

fn key() -> AuditKey {
    AuditKey::from_bytes([7; 32])
}

fn actions() -> Vec<FlightAction> {
    let intent = Intent {
        command_id: CommandId::try_new(7).expect("id"),
        step_mm: Millimeters::try_new(2).expect("step"),
        command_hash: Digest::new([1; 32]),
    };
    let command_id = intent.command_id;
    let now = MonotonicNanos::new(5);
    vec![
        FlightAction::Step {
            now,
            event: InboundEvent::SubmitActuation(intent),
        },
        FlightAction::Step {
            now,
            event: InboundEvent::IntentPersisted(intent),
        },
        FlightAction::Step {
            now,
            event: InboundEvent::BusConfirmed { command_id },
        },
        FlightAction::Step {
            now,
            event: InboundEvent::BusTimedOut { command_id },
        },
        FlightAction::Step {
            now,
            event: InboundEvent::Tick,
        },
        FlightAction::Claim { now, command_id },
    ]
}

const SEAL: &[u8] = &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn sealed(path: &Path) -> AuditKey {
    let key = key();
    let mut log = FlightLog::create(path, config()).expect("create");
    for action in actions() {
        log.append(action, &key).expect("append");
    }
    log.seal(SEAL, &key).expect("seal");
    key
}

fn tamper(source: &Path, target: &Path, sql: &str) {
    std::fs::copy(source, target).expect("copy");
    Connection::open(target)
        .expect("db")
        .execute_batch(sql)
        .expect("tamper");
}

/// [INV-FLIGHT-02] A session replays only after exactly one terminal seal.
#[test]
fn sealed_session_round_trips_every_action() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    for action in actions() {
        log.append(action, &key).expect("append");
    }
    log.seal(SEAL, &key).expect("seal");
    let session = FlightLog::open(&path, &key).expect("open");
    assert_eq!(session.config(), config());
    assert_eq!(session.actions(), actions());
    assert_eq!(session.sealed_state(), SEAL);
}

#[test]
fn unsealed_and_reused_sessions_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    log.append(actions().into_iter().next().expect("action"), &key)
        .expect("append");
    assert_eq!(
        FlightLog::open(&path, &key).expect_err("unsealed").kind(),
        PortErrorKind::Ambiguous
    );
    assert!(FlightLog::create(&path, config()).is_err());
    log.seal(SEAL, &key).expect("seal");
    assert!(
        log.append(actions().into_iter().next().expect("action"), &key)
            .is_err()
    );
    assert!(log.seal(SEAL, &key).is_err());
}

#[test]
fn malformed_or_incomplete_journals_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    assert!(decode_action(&[0; 8]).is_err(), "short record");
    for (label, payload, sequence) in [
        (
            "unknown tag",
            {
                let mut value = vec![0; 8];
                value.push(9);
                value
            },
            None,
        ),
        (
            "trailing tick",
            {
                let mut value = vec![0; 8];
                value.extend_from_slice(&[4, 1]);
                value
            },
            None,
        ),
        (
            "gap",
            {
                let mut value = vec![0; 8];
                value.push(4);
                value
            },
            Some(5_i64),
        ),
    ] {
        let path = dir.path().join(format!("{label}.db"));
        let log = FlightLog::create(&path, config()).expect("create");
        let result = match sequence {
            Some(sequence) => log.0.execute(
                "INSERT INTO actions(sequence,payload) VALUES(?1,?2)",
                rusqlite::params![sequence, payload],
            ),
            None => log
                .0
                .execute("INSERT INTO actions(payload) VALUES(?1)", [payload]),
        };
        result.expect("inject malformed record");
        log.0
            .execute("INSERT INTO seal(singleton,state) VALUES(1,?1)", [SEAL])
            .expect("seal");
        assert!(FlightLog::open(&path, &key()).is_err(), "{label}");
    }
}

/// [INV-FLIGHT-01] Recorded actions keep contiguous immutable sequence numbers.
#[test]
fn recorded_rows_are_append_only() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    log.append(actions().into_iter().next().expect("action"), &key)
        .expect("append");
    log.seal(SEAL, &key).expect("seal");
    for sql in [
        "DELETE FROM actions",
        "UPDATE actions SET payload=zeroblob(9)",
        "UPDATE seal SET state=zeroblob(15)",
        "DELETE FROM session",
        "DELETE FROM audit",
        "UPDATE audit SET payload=zeroblob(9)",
        "DELETE FROM checkpoint",
        "UPDATE checkpoint SET mac=zeroblob(32)",
    ] {
        assert!(log.0.execute(sql, []).is_err(), "{sql}");
    }
    assert!(
        log.0
            .execute(
                "INSERT INTO audit(sequence,prev_hash,entry_hash,payload,mac) \
                 VALUES(99,zeroblob(32),zeroblob(32),zeroblob(1),zeroblob(32))",
                [],
            )
            .is_err(),
        "audit grows after checkpoint"
    );
}

#[test]
fn audit_key_debug_is_redacted() {
    let rendered = format!("{:?}", AuditKey::from_bytes([0xAB; 32]));
    assert_eq!(rendered, "AuditKey([REDACTED])");
    assert!(!rendered.contains("171"));
}

fn write_key(path: &Path, bytes: &[u8], mode: u32) {
    std::fs::write(path, bytes).expect("write key");
    set_mode(path, mode);
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("mode");
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

#[test]
fn audit_key_file_accepts_owner_only_key() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("audit.key");
    write_key(&path, &[0xAB; 32], 0o600);
    let key = AuditKey::from_file(&path).expect("valid key");
    assert_eq!(format!("{key:?}"), "AuditKey([REDACTED])");
}

#[cfg(unix)]
#[test]
fn audit_key_file_rejects_group_or_other_access() {
    let dir = tempfile::tempdir().expect("dir");
    for mode in [0o640, 0o604, 0o644, 0o660] {
        let path = dir.path().join(format!("audit-{mode:o}.key"));
        write_key(&path, &[1; 32], mode);
        assert!(AuditKey::from_file(&path).is_err(), "{mode:o}");
    }
}

#[cfg(unix)]
#[test]
fn audit_key_file_rejects_symlinks_and_non_regular_files() {
    let dir = tempfile::tempdir().expect("dir");
    let real = dir.path().join("real.key");
    write_key(&real, &[2; 32], 0o600);
    let link = dir.path().join("link.key");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    assert!(AuditKey::from_file(&link).is_err());
    assert!(AuditKey::from_file(dir.path()).is_err());
}

#[test]
fn audit_key_file_rejects_wrong_length_or_missing_file() {
    let dir = tempfile::tempdir().expect("dir");
    for length in [0_usize, 31, 33] {
        let path = dir.path().join(format!("audit-{length}.key"));
        write_key(&path, &vec![3; length], 0o600);
        assert!(AuditKey::from_file(&path).is_err(), "{length}");
    }
    assert!(AuditKey::from_file(&dir.path().join("absent.key")).is_err());
}

#[test]
fn configuration_bounds_and_accessors_round_trip() {
    assert!(FlightConfig::try_new(0, 1, MonotonicNanos::new(0)).is_err());
    assert!(FlightConfig::try_new(1, 0, MonotonicNanos::new(0)).is_err());
    let config = config();
    assert_eq!(config.active_slots_max(), 4);
    assert_eq!(config.watchdog_lease_ns_max(), 10);
    assert_eq!(config.armed_at(), MonotonicNanos::new(1));
}

#[test]
fn codec_rejects_impossible_lengths() {
    let mut short_intent = vec![0; 8];
    short_intent.push(0);
    let mut wrong_sized_id = vec![0; 8];
    wrong_sized_id.push(2);
    wrong_sized_id.extend_from_slice(&[0; 44]);
    let mut wrong_sized_claim = vec![0; 8];
    wrong_sized_claim.push(5);
    wrong_sized_claim.extend_from_slice(&[0; 44]);
    for bytes in [vec![0; 54], short_intent, wrong_sized_id, wrong_sized_claim] {
        assert!(decode_action(&bytes).is_err());
    }
}

#[test]
fn creation_sealing_and_reads_reject_invalid_state() {
    let dir = tempfile::tempdir().expect("dir");
    let unrelated = dir.path().join("unrelated.db");
    let connection = rusqlite::Connection::open(&unrelated).expect("db");
    connection
        .execute_batch("CREATE TABLE other(id INTEGER);")
        .expect("schema");
    assert!(FlightLog::create(&unrelated, config()).is_err());

    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    assert!(log.seal(&[0; 14], &key).is_err(), "short seal");
    log.append(actions().into_iter().next().expect("action"), &key)
        .expect("append");
    log.seal(SEAL, &key).expect("seal");
    drop(log);

    let wrong = dir.path().join("wrong.db");
    std::fs::copy(&path, &wrong).expect("copy");
    rusqlite::Connection::open(&wrong)
        .expect("db")
        .pragma_update(None, "application_id", 1)
        .expect("tamper identity");
    assert!(FlightLog::open(&wrong, &key).is_err());

    let broken = dir.path().join("broken.db");
    std::fs::copy(&path, &broken).expect("copy");
    rusqlite::Connection::open(&broken)
        .expect("db")
        .execute_batch("DROP TRIGGER retain_action;")
        .expect("drop trigger");
    assert!(FlightLog::open(&broken, &key).is_err());
}

/// [WIRE-05] [INV-FLIGHT-03] Every audit column is bound by the chain or its MAC.
#[test]
fn tampered_audit_rows_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    for (label, change) in [
        (
            "payload",
            "UPDATE audit SET payload=zeroblob(9) WHERE sequence=1",
        ),
        (
            "prev_hash",
            "UPDATE audit SET prev_hash=zeroblob(32) WHERE sequence=2",
        ),
        (
            "entry_hash",
            "UPDATE audit SET entry_hash=zeroblob(32) WHERE sequence=1",
        ),
        ("mac", "UPDATE audit SET mac=zeroblob(32) WHERE sequence=1"),
    ] {
        let target = dir.path().join(format!("{label}.db"));
        tamper(
            &source,
            &target,
            &format!("DROP TRIGGER immutable_audit; {change}; {IMMUTABLE_AUDIT}"),
        );
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}

/// [WIRE-05] Truncating the tail or dropping the checkpoint is rejected.
#[test]
fn deleted_audit_tail_or_checkpoint_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    for (label, sql) in [
        (
            "tail",
            format!(
                "DROP TRIGGER retain_audit; \
                 DELETE FROM audit WHERE sequence=(SELECT max(sequence) FROM audit); \
                 {RETAIN_AUDIT}"
            ),
        ),
        (
            "checkpoint",
            format!("DROP TRIGGER retain_checkpoint; DELETE FROM checkpoint; {RETAIN_CHECKPOINT}"),
        ),
    ] {
        let target = dir.path().join(format!("{label}.db"));
        tamper(&source, &target, &sql);
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}

/// [WIRE-05] A stale checkpoint MAC rejects an otherwise rewritten chain.
#[test]
fn checkpoint_mac_is_verified() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    let target = dir.path().join("checkpoint.db");
    tamper(
        &source,
        &target,
        &format!(
            "DROP TRIGGER immutable_checkpoint; \
             UPDATE checkpoint SET mac=zeroblob(32); \
             {IMMUTABLE_CHECKPOINT}"
        ),
    );
    assert!(FlightLog::open(&target, &key).is_err());
}

/// [WIRE-05] Rewriting every audit row consistently without the key still fails.
#[test]
fn consistently_rewritten_chain_without_key_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    let target = dir.path().join("rewritten.db");
    std::fs::copy(&source, &target).expect("copy");
    let connection = Connection::open(&target).expect("db");
    connection
        .execute_batch("DROP TRIGGER immutable_audit;")
        .expect("drop");
    let rows: Vec<(i64, Vec<u8>)> = {
        let mut statement = connection
            .prepare("SELECT sequence,payload FROM audit ORDER BY sequence")
            .expect("select");
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("rows");
        rows.collect::<Result<_, rusqlite::Error>>()
            .expect("collect")
    };
    let attacker_key = [9_u8; 32];
    let mut previous = [0_u8; 32];
    for (sequence, payload) in rows {
        let sequence_bytes = u64::try_from(sequence).expect("sequence").to_be_bytes();
        let mut hasher = Sha256::new();
        hasher.update(ENTRY_DOMAIN);
        hasher.update(sequence_bytes);
        hasher.update(previous);
        hasher.update(&payload);
        let entry_hash: [u8; 32] = hasher.finalize().into();
        let mut mac = Hmac::<Sha256>::new_from_slice(&attacker_key).expect("mac");
        mac.update(ENTRY_DOMAIN);
        mac.update(&sequence_bytes);
        mac.update(&previous);
        mac.update(&payload);
        let tag = mac.finalize().into_bytes();
        connection
            .execute(
                "UPDATE audit SET prev_hash=?2,entry_hash=?3,mac=?4 WHERE sequence=?1",
                params![
                    sequence,
                    previous.as_slice(),
                    entry_hash.as_slice(),
                    tag.as_slice()
                ],
            )
            .expect("rewrite");
        previous = entry_hash;
    }
    connection
        .execute_batch(IMMUTABLE_AUDIT)
        .expect("restore trigger");
    assert!(FlightLog::open(&target, &key).is_err());
}

fn legacy_snapshot(path: &Path) {
    let connection = Connection::open(path).expect("db");
    connection.execute_batch(MIGRATION_LEDGER).expect("ledger");
    connection.execute_batch(FLIGHT_SCHEMA).expect("v1 schema");
    connection
        .execute(
            "INSERT INTO schema_migrations(version,checksum) VALUES(1,?1)",
            [Sha256::digest(FLIGHT_SCHEMA.as_bytes()).to_vec()],
        )
        .expect("ledger row");
    let slots = 4_u64.to_be_bytes();
    let lease = 10_u64.to_be_bytes();
    let armed = 1_u64.to_be_bytes();
    connection
        .execute(
            "INSERT INTO session(singleton,active_slots,lease_ns,armed_at) VALUES(1,?1,?2,?3)",
            params![slots.as_slice(), lease.as_slice(), armed.as_slice()],
        )
        .expect("session");
    connection
        .execute(
            "INSERT INTO actions(payload) VALUES(?1)",
            [encode_action(actions().into_iter().next().expect("action"))],
        )
        .expect("action");
    connection
        .execute("INSERT INTO seal(singleton,state) VALUES(1,?1)", [SEAL])
        .expect("seal");
    connection
        .pragma_update(None, "application_id", FLIGHT_APPLICATION_ID)
        .expect("application id");
    connection
        .pragma_update(None, "user_version", 1)
        .expect("v1 version");
}

/// [STOR-05] A v1 snapshot migrates to v2, while unaudited history fails closed.
#[test]
fn legacy_snapshot_upgrades_and_unaudited_history_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    legacy_snapshot(&path);
    let error = FlightLog::open(&path, &key()).expect_err("v1 has no audit checkpoint");
    assert_eq!(error.kind(), PortErrorKind::Permanent);
    let connection = Connection::open(&path).expect("db");
    let version: i64 = connection
        .pragma_query_one(None, "user_version")
        .expect("version");
    assert_eq!(version, 2, "v2 migration applied");
    let objects: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('audit','checkpoint','immutable_audit')",
            [],
            |row| row.get(0),
        )
        .expect("objects");
    assert_eq!(objects, 3);
    assert_eq!(FLIGHT_MIGRATIONS.len(), 2);
    // The intent database keeps its own v1 identity.
    let intent = dir.path().join("intent.db");
    let mut db = Connection::open(&intent).expect("db");
    crate::schema::initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true)
        .expect("intent");
    assert_eq!(
        crate::schema::identity(&db).expect("identity"),
        (INTENT_APPLICATION_ID, 1)
    );
}
