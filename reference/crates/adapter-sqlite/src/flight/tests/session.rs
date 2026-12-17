//! Session lifecycle, codec, sealed reads and append-only rows.

use demo_core::MonotonicNanos;
use demo_ports::PortErrorKind;

use super::super::codec::decode_action;
use super::super::{FlightConfig, FlightLog};
use super::support::{SEAL, actions, config, key};

/// [MEM-11] Explicit close reports success and keeps the sealed session readable.
#[test]
fn close_persists_sealed_session_and_consumes_the_handle() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    log.append(actions().into_iter().next().expect("action"), &key)
        .expect("append");
    log.seal(SEAL, &key).expect("seal");
    log.close().expect("close");
    let session = FlightLog::open(&path, &key).expect("reopen");
    assert_eq!(session.sealed_state(), SEAL);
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
            Some(sequence) => log.connection.execute(
                "INSERT INTO actions(sequence,payload) VALUES(?1,?2)",
                rusqlite::params![sequence, payload],
            ),
            None => log
                .connection
                .execute("INSERT INTO actions(payload) VALUES(?1)", [payload]),
        };
        result.expect("inject malformed record");
        log.connection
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
        assert!(log.connection.execute(sql, []).is_err(), "{sql}");
    }
    assert!(
        log.connection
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
