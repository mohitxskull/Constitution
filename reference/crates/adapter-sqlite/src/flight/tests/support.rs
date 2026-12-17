//! Shared fixtures for the flight-journal test modules.

use std::path::{Path, PathBuf};

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_ports::InboundEvent;
use rusqlite::Connection;

use super::super::audit::{self, CHECKPOINT_INTERVAL};
use super::super::{AuditKey, AuditWitness, FlightAction, FlightConfig, FlightLog};

pub(super) const IMMUTABLE_AUDIT: &str = "CREATE TRIGGER immutable_audit BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;";
pub(super) const RETAIN_AUDIT: &str = "CREATE TRIGGER retain_audit BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END;";
pub(super) const IMMUTABLE_CHECKPOINT: &str = "CREATE TRIGGER immutable_checkpoint BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;";
pub(super) const RETAIN_CHECKPOINT: &str = "CREATE TRIGGER retain_checkpoint BEFORE DELETE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END;";
pub(super) const IMMUTABLE_SESSION: &str = "CREATE TRIGGER immutable_session BEFORE UPDATE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;";
pub(super) const SEALED_CHECKPOINT: &str = "CREATE TRIGGER sealed_checkpoint BEFORE INSERT ON checkpoint WHEN EXISTS(SELECT 1 FROM seal) BEGIN SELECT RAISE(ABORT,'sealed'); END;";

pub(super) fn config() -> FlightConfig {
    FlightConfig::try_new(4, 10, MonotonicNanos::new(1)).expect("bounds")
}

pub(super) fn key() -> AuditKey {
    AuditKey::from_bytes([7; 32])
}

pub(super) fn actions() -> Vec<FlightAction> {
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

pub(super) const SEAL: &[u8] = &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

pub(super) fn tick(now: u64) -> FlightAction {
    FlightAction::Step {
        now: MonotonicNanos::new(now),
        event: InboundEvent::Tick,
    }
}

pub(super) fn append_ticks(log: &mut FlightLog, key: &AuditKey, count: u64) {
    for index in 0..count {
        log.append(tick(index), key).expect("append");
    }
}

/// Append claims: 17-byte payloads long enough to masquerade as a seal state.
pub(super) fn append_claims(log: &mut FlightLog, key: &AuditKey, count: u64) {
    let command_id = CommandId::try_new(1).expect("id");
    for index in 0..count {
        log.append(
            FlightAction::Claim {
                now: MonotonicNanos::new(index),
                command_id,
            },
            key,
        )
        .expect("append");
    }
}

/// Append one action's audit entry without its periodic checkpoint.
///
/// The production path appends both inserts in one transaction; the crash
/// matrix splits them so a `SIGKILL` can land exactly between the two.
pub(super) fn append_action_entry(
    connection: &Connection,
    payload: &[u8],
    genesis: &[u8; 32],
    key: &AuditKey,
) {
    let link = audit::next(connection, genesis).expect("audit link");
    audit::append(connection, audit::RecordKind::Action, &link, payload, key).expect("audit entry");
}

pub(super) fn checkpoint_count(log: &FlightLog) -> i64 {
    log.connection
        .query_row("SELECT count(*) FROM checkpoint", [], |row| row.get(0))
        .expect("checkpoint count")
}

pub(super) fn sealed(path: &Path) -> AuditKey {
    let key = key();
    let mut log = FlightLog::create(path, config()).expect("create");
    for action in actions() {
        log.append(action, &key).expect("append");
    }
    log.seal(SEAL, &key).expect("seal");
    key
}

pub(super) fn tamper(source: &Path, target: &Path, sql: &str) {
    std::fs::copy(source, target).expect("copy");
    Connection::open(target)
        .expect("db")
        .execute_batch(sql)
        .expect("tamper");
}

pub(super) fn anchored(dir: &Path) -> (PathBuf, PathBuf, AuditKey) {
    let path = dir.join("flight.db");
    let witness_path = dir.join("witness.bin");
    let key = key();
    let witness = AuditWitness::create(&witness_path).expect("witness");
    let mut log = FlightLog::create_with_witness(&path, config(), witness).expect("create");
    for action in actions() {
        log.append(action, &key).expect("append");
    }
    log.seal(SEAL, &key).expect("seal");
    log.close().expect("close");
    (path, witness_path, key)
}

pub(super) fn anchored_interval(dir: &Path) -> (PathBuf, PathBuf, AuditKey) {
    let path = dir.join("flight.db");
    let witness_path = dir.join("witness.bin");
    let key = key();
    let witness = AuditWitness::create(&witness_path).expect("witness");
    let mut log = FlightLog::create_with_witness(&path, config(), witness).expect("create");
    append_ticks(&mut log, &key, CHECKPOINT_INTERVAL);
    log.seal(SEAL, &key).expect("seal");
    log.close().expect("close");
    (path, witness_path, key)
}

pub(super) fn tamper_witness(path: &Path, change: impl FnOnce(&mut Vec<u8>)) {
    let mut bytes = std::fs::read(path).expect("read witness");
    change(&mut bytes);
    std::fs::write(path, bytes).expect("write witness");
}
