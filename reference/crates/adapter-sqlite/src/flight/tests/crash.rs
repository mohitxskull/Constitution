//! `[STOR-05]` `[STOR-06]` `[VER-05]` Real `SIGKILL` crash injection at flight
//! commit boundaries: the database is never bricked and the witness reconciles.
//!
//! A disposable child process writes a committed prefix, stops at one injected
//! point, and is killed by this test. Reopening proves the database either
//! serves that committed prefix or fails closed with a typed error; an
//! unanchored checkpoint is repaired by reconciliation, and a torn witness tail
//! is rejected before it is truncated to the last complete record.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

use demo_ports::Error;

use crate::error::{INVALID, UNSEALED, WITNESS_BEHIND};

use super::super::audit::{CHECKPOINT_INTERVAL, genesis};
use super::super::codec::encode_action;
use super::super::driver::ACTION_INSERT;
use super::super::{AuditKey, AuditWitness, CheckpointWitness, FlightLog, WitnessRecord};
use super::support::{SEAL, append_action_entry, config, key, tick};

/// Bytes written before a simulated crash in the middle of a witness record.
///
/// The durable record width is 72 bytes, so this suffix never parses as a
/// complete record: it must be rejected, then truncated for recovery.
const TORN_SUFFIX_BYTES: usize = 40;

/// Injected stop point for the disposable writer process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrashPoint {
    /// Action row inserted, audit entry not yet appended (one open transaction).
    AfterActionInsert,
    /// Audit entry appended, periodic checkpoint not yet appended (one transaction).
    AfterAuditAppend,
    /// Terminal checkpoint committed, witness anchor not yet completed.
    AfterCheckpointCommit,
    /// Periodic checkpoint committed, witness anchor not yet completed.
    AfterPeriodicCheckpointCommit,
    /// Witness record partially written and synced, anchor never completed.
    MidWitnessWrite,
}

impl CrashPoint {
    /// Parse the point passed after `--` by the parent crash test.
    fn parse(point: &str) -> Option<Self> {
        [
            ("after-action-insert", Self::AfterActionInsert),
            ("after-audit-append", Self::AfterAuditAppend),
            ("after-checkpoint-commit", Self::AfterCheckpointCommit),
            (
                "after-periodic-checkpoint-commit",
                Self::AfterPeriodicCheckpointCommit,
            ),
            ("mid-witness-write", Self::MidWitnessWrite),
        ]
        .into_iter()
        .find_map(|(name, parsed)| (name == point).then_some(parsed))
    }
}

/// Witness that stops the child exactly at an anchoring boundary.
#[derive(Debug)]
struct CrashingWitness {
    path: PathBuf,
    point: CrashPoint,
}

impl CheckpointWitness for CrashingWitness {
    fn anchor(
        &mut self,
        _sequence: i64,
        _entry_hash: &[u8; 32],
        _mac: &[u8; 32],
    ) -> Result<(), Error> {
        if self.point == CrashPoint::MidWitnessWrite {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(&self.path)
                .expect("open witness");
            file.write_all(&[0_u8; TORN_SUFFIX_BYTES])
                .expect("torn witness suffix");
            file.sync_all().expect("sync torn suffix");
        }
        wait_for_kill();
        Ok(())
    }

    fn latest(&self) -> Result<Option<WitnessRecord>, Error> {
        AuditWitness::open(&self.path)?.latest()
    }
}

/// Announce the injected boundary and block until the parent kills this process.
///
/// Keep in sync with `crate::driver::tests::wait_for_kill`.
fn wait_for_kill() {
    let mut output = std::io::stdout().lock();
    writeln!(output, "AT_CRASH_BOUNDARY").expect("notify");
    output.flush().expect("flush");
    std::io::stdin()
        .read_exact(&mut [0_u8; 1])
        .expect("unexpected parent disconnect");
}

/// Read the injected crash point passed after `--` by the parent crash test.
///
/// Keep in sync with `crate::driver::tests::crash_point`.
fn crash_point() -> Option<String> {
    let mut args = std::env::args().skip_while(|arg| arg != "--");
    args.next()?;
    args.next()
}

/// Write a committed prefix, then stop at `point` until the parent kills us.
fn interrupted_writer(point: &str) {
    let Some(point) = CrashPoint::parse(point) else {
        return;
    };
    let key = key();
    let witness_path = Path::new("witness.bin");
    drop(AuditWitness::create(witness_path).expect("witness"));
    let witness = CrashingWitness {
        path: witness_path.to_path_buf(),
        point,
    };
    let mut log = FlightLog::create_with_witness(Path::new("flight.db"), config(), witness)
        .expect("child creates flight log");
    let interval = CHECKPOINT_INTERVAL.checked_sub(1).expect("interval");
    for index in 0..interval {
        log.append(tick(index), &key).expect("prefix append");
    }
    match point {
        CrashPoint::AfterActionInsert | CrashPoint::AfterAuditAppend => {
            partial_transaction(&mut log, point, &key);
        }
        CrashPoint::AfterCheckpointCommit | CrashPoint::MidWitnessWrite => {
            log.seal(SEAL, &key).expect("seal before anchor");
        }
        CrashPoint::AfterPeriodicCheckpointCommit => {
            log.append(tick(interval), &key).expect("interval append");
        }
    }
}

/// Leave one transaction open with only its `point` statements applied.
fn partial_transaction(log: &mut FlightLog, point: CrashPoint, key: &AuditKey) {
    let bounds = config();
    let root = genesis(
        u64::from(bounds.active_slots_max()),
        bounds.watchdog_lease_ns_max(),
        bounds.armed_at().as_u64(),
    );
    let payload = encode_action(tick(CHECKPOINT_INTERVAL.checked_sub(1).expect("interval")));
    let tx = log
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .expect("write transaction");
    tx.execute(ACTION_INSERT, [payload.as_slice()])
        .expect("action insert");
    if point == CrashPoint::AfterAuditAppend {
        append_action_entry(&tx, &payload, &root, key);
    }
    wait_for_kill();
}

/// Spawn the child writer, wait for its boundary marker, then `SIGKILL` it.
fn interrupt(dir: &Path, point: &str) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::sync_channel;

    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .current_dir(dir)
        .args([
            "--exact",
            "flight::tests::crash::flight_crash_matrix_recovers_committed_prefix",
            "--nocapture",
            "--",
            point,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let pipe = child.stdout.take().expect("stdout");
    let (sender, receiver) = sync_channel(1);
    let reader = std::thread::spawn(move || {
        let found = BufReader::new(pipe)
            .lines()
            .take(16)
            .any(|line| line.is_ok_and(|text| text.contains("AT_CRASH_BOUNDARY")));
        sender.send(found)
    });
    let reached = receiver.recv_timeout(std::time::Duration::from_secs(15));
    let killed = child.kill();
    let status = child.wait().expect("reap child");
    reader.join().expect("reader").expect("send");
    assert_eq!(reached, Ok(true), "{point}");
    killed.expect("SIGKILL");
    assert_eq!(status.signal(), Some(9), "{point}");
}

/// Kill the child at `point` and keep its directory alive for the assertions.
fn crash_case(point: &str) -> (tempfile::TempDir, PathBuf, AuditKey) {
    let dir = tempfile::tempdir().expect("directory");
    interrupt(dir.path(), point);
    let path = dir.path().join("flight.db");
    (dir, path, key())
}

/// Committed row counts: actions, audit entries, checkpoints, seals.
fn row_counts(path: &Path) -> (i64, i64, i64, i64) {
    let connection = Connection::open(path).expect("database");
    let count = |sql: &str| {
        connection
            .query_row(sql, [], |row| row.get::<_, i64>(0))
            .expect("row count")
    };
    (
        count("SELECT count(*) FROM actions"),
        count("SELECT count(*) FROM audit"),
        count("SELECT count(*) FROM checkpoint"),
        count("SELECT count(*) FROM seal"),
    )
}

/// A kill inside a transaction must roll it back to the committed prefix.
fn mid_transaction_kill_keeps_committed_prefix(point: &str) {
    let (dir, path, key) = crash_case(point);
    let prefix =
        i64::try_from(CHECKPOINT_INTERVAL.checked_sub(1).expect("prefix")).expect("prefix fits");
    let error = FlightLog::open(&path, &key).expect_err("unsealed session fails closed");
    assert_eq!(error, UNSEALED, "{point}");
    assert_eq!(row_counts(&path), (prefix, prefix, 0, 0), "{point}");
    let mut witness = AuditWitness::open(&dir.path().join("witness.bin")).expect("witness");
    assert_eq!(
        FlightLog::reconcile(&path, &mut witness, &key).expect("reconcile"),
        0,
        "{point}"
    );
}

/// A committed terminal checkpoint without its witness anchor is repairable.
fn unanchored_terminal_checkpoint_reconciles() {
    let (dir, path, key) = crash_case("after-checkpoint-commit");
    let witness_path = dir.path().join("witness.bin");
    let session = FlightLog::open(&path, &key).expect("committed seal opens");
    assert_eq!(session.sealed_state(), SEAL);
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    assert_eq!(
        witness.latest().expect("latest"),
        None,
        "anchor never completed"
    );
    let error = FlightLog::open_with_witness(&path, &key, &witness).expect_err("missing anchor");
    assert_eq!(error, WITNESS_BEHIND);
    assert_eq!(
        FlightLog::reconcile(&path, &mut witness, &key).expect("reconcile"),
        1
    );
    FlightLog::open_with_witness(&path, &key, &witness).expect("anchored");
}

/// A committed periodic checkpoint without its witness anchor is repairable.
fn unanchored_periodic_checkpoint_reconciles() {
    let (dir, path, key) = crash_case("after-periodic-checkpoint-commit");
    let error = FlightLog::open(&path, &key).expect_err("session is unsealed");
    assert_eq!(error, UNSEALED);
    assert_eq!(row_counts(&path).2, 1, "periodic checkpoint committed");
    let mut witness = AuditWitness::open(&dir.path().join("witness.bin")).expect("witness");
    assert_eq!(
        FlightLog::reconcile(&path, &mut witness, &key).expect("reconcile"),
        1
    );
    assert_eq!(
        FlightLog::open(&path, &key).expect_err("still unsealed"),
        UNSEALED
    );
}

/// A torn witness tail is rejected, then dropped without losing the anchor.
fn torn_witness_tail_is_rejected_then_repaired() {
    let (dir, path, key) = crash_case("mid-witness-write");
    let witness_path = dir.path().join("witness.bin");
    FlightLog::open(&path, &key).expect("sealed database survives");
    assert_eq!(
        std::fs::metadata(&witness_path).expect("metadata").len(),
        u64::try_from(TORN_SUFFIX_BYTES).expect("suffix width"),
        "only an incomplete record was persisted"
    );
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    let error = witness.latest().expect_err("torn tail is rejected");
    assert_eq!(error, INVALID);
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());
    assert!(
        FlightLog::reconcile(&path, &mut witness, &key).is_err(),
        "a torn tail is never trusted or extended"
    );
    // The incomplete suffix is the only damage: drop it, keep complete records
    // (none here, since the torn record was the first append).
    std::fs::OpenOptions::new()
        .write(true)
        .open(&witness_path)
        .expect("witness")
        .set_len(0)
        .expect("truncate incomplete suffix");
    assert_eq!(
        FlightLog::reconcile(&path, &mut witness, &key).expect("reconcile"),
        1
    );
    FlightLog::open_with_witness(&path, &key, &witness).expect("recovered");
}

#[test]
fn flight_crash_matrix_recovers_committed_prefix() {
    if let Some(point) = crash_point() {
        interrupted_writer(&point);
        return;
    }
    mid_transaction_kill_keeps_committed_prefix("after-action-insert");
    mid_transaction_kill_keeps_committed_prefix("after-audit-append");
    unanchored_terminal_checkpoint_reconciles();
    unanchored_periodic_checkpoint_reconciles();
    torn_witness_tail_is_rejected_then_repaired();
}
