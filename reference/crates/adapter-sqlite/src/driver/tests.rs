//! [INV-SQL-01..02] Recovery uses committed state, never the fate of the caller.

use super::*;
use crate::canonical_intent;
use demo_core::{CommandId, Millimeters, WatchdogLease, evaluate_admission};

fn sample() -> Intent {
    canonical_intent(
        CommandId::try_new(u64::MAX).expect("key"),
        Millimeters::try_new(12).expect("bounded"),
    )
}

fn apply(journal: &mut Journal, intent: Intent) -> Result<bool, Error> {
    let now = MonotonicNanos::new(1);
    let lease = WatchdogLease::confirmed(now, 10).expect("grant");
    let permit = lease
        .claim(
            now,
            &mut Some(evaluate_admission(intent).expect("approval")),
        )
        .expect("handoff");
    journal.apply(permit, || now)
}

/// [INV-SQL-01] Each key names one immutable intent and at most one local effect.
#[test]
fn journal_requires_exact_intents_and_retains_history() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("journal.db");
    let mut db = Journal::open(&path).expect("database");
    let intent = sample();
    assert_eq!(apply(&mut db, intent), Err(DENIED));
    let bad = Intent {
        command_hash: demo_core::Digest::new([0; 32]),
        ..intent
    };
    assert_eq!(db.persist_intent(bad), Err(CONFLICT));
    db.persist_intent(intent).expect("record");
    db.persist_intent(intent).expect("same request");
    assert_eq!(
        db.persist_intent(canonical_intent(intent.command_id, Millimeters::default())),
        Err(CONFLICT)
    );
    assert_eq!(apply(&mut db, intent), Ok(true));
    let mut reopened = Journal::open(&path).expect("second connection");
    assert_eq!(apply(&mut reopened, intent), Ok(false));
    for mutation in [
        "DELETE FROM effects",
        "UPDATE effects SET id=id",
        "DELETE FROM intents",
        "UPDATE intents SET step_mm=3",
        "INSERT OR REPLACE INTO effects SELECT * FROM effects",
    ] {
        assert!(db.0.execute(mutation, []).is_err(), "{mutation}");
    }
    assert_eq!(reopened.recover(intent), Ok(Recovery::Applied));
}

/// [MEM-11] Explicit close consumes the handle after committed rows are durable.
#[test]
fn close_persists_committed_rows_and_consumes_the_handle() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("journal.db");
    let mut db = Journal::open(&path).expect("database");
    db.persist_intent(sample()).expect("persist");
    db.close().expect("close");
    let db = Journal::open(&path).expect("reopen");
    assert_eq!(db.recover(sample()), Ok(Recovery::Pending));
}

#[test]
fn journal_rejects_unrelated_database_and_unknown_version() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("unrelated.db");
    let db = Connection::open(&path).expect("db");
    db.execute_batch("CREATE TABLE other(id INTEGER);")
        .expect("schema");
    assert!(Journal::open(&path).is_err());
    db.execute_batch("DROP TABLE other; PRAGMA user_version=2;")
        .expect("future schema");
    assert!(Journal::open(&path).is_err());
}

#[cfg(unix)]
fn wait_for_kill() {
    use std::io::{Read, Write};
    let mut output = std::io::stdout().lock();
    writeln!(output, "AT_COMMIT_BOUNDARY").expect("notify");
    output.flush().expect("flush");
    std::io::stdin()
        .read_exact(&mut [0_u8])
        .expect("unexpected parent disconnect");
}

#[cfg(unix)]
fn interrupted_writer(point: &str) {
    let mut db = Journal::open(Path::new("journal.db")).expect("child opens journal");
    let intent = sample();
    let tx =
        db.0.transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("intent tx");
    stage_intent(&tx, intent).expect("intent");
    if point == "before-intent" {
        wait_for_kill();
        return;
    }
    tx.commit().expect("commit intent");
    if point == "after-intent" {
        wait_for_kill();
        return;
    }
    let tx =
        db.0.transaction_with_behavior(TransactionBehavior::Immediate)
            .expect("effect tx");
    assert_eq!(stage_effect(&tx, intent), Ok(true));
    if point == "before-effect" {
        wait_for_kill();
        return;
    }
    assert_eq!(point, "after-effect");
    tx.commit().expect("commit effect");
    wait_for_kill();
}

/// Read the injected cut point passed after `--` by the parent crash test.
#[cfg(unix)]
fn crash_point() -> Option<String> {
    let mut args = std::env::args().skip_while(|arg| arg != "--");
    args.next()?;
    args.next()
}

#[cfg(unix)]
fn interrupt(dir: &Path, point: &str) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::sync_channel;

    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .current_dir(dir)
        .args([
            "--exact",
            "driver::tests::journal_crash_matrix_recovers_committed_prefix",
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
            .any(|line| line.is_ok_and(|text| text.contains("AT_COMMIT_BOUNDARY")));
        sender.send(found)
    });
    let reached = receiver.recv_timeout(std::time::Duration::from_secs(15));
    let killed = child.kill();
    let status = child.wait().expect("reap child");
    reader.join().expect("reader").expect("send");
    assert_eq!(reached, Ok(true), "{point}");
    killed.expect("SIGKILL");
    assert_eq!(status.signal(), Some(9));
}

#[cfg(unix)]
#[test]
fn journal_crash_matrix_recovers_committed_prefix() {
    if let Some(point) = crash_point() {
        interrupted_writer(&point);
        return;
    }
    for (point, expected) in [
        ("before-intent", Recovery::Absent),
        ("after-intent", Recovery::Pending),
        ("before-effect", Recovery::Pending),
        ("after-effect", Recovery::Applied),
    ] {
        let dir = tempfile::tempdir().expect("directory");
        interrupt(dir.path(), point);
        let mut db = Journal::open(&dir.path().join("journal.db")).expect("reopen");
        let intent = sample();
        assert_eq!(db.recover(intent), Ok(expected), "{point}");
        db.persist_intent(intent).expect("retry intent");
        assert_eq!(apply(&mut db, intent), Ok(expected != Recovery::Applied));
        assert_eq!(apply(&mut db, intent), Ok(false));
        let count: u32 =
            db.0.query_row("SELECT count(*) FROM effects", [], |row| row.get(0))
                .expect("count");
        assert_eq!(count, 1);
    }
}

/// [INV-SQL-02] Only a matching committed intent may produce an effect.
#[test]
fn pending_intent_blocks_new_work_across_connections() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("journal.db");
    let first = sample();
    let second = canonical_intent(CommandId::try_new(1).expect("second"), first.step_mm);
    let mut writer = Journal::open(&path).expect("writer");
    let mut other = Journal::open(&path).expect("other");
    writer.persist_intent(first).expect("pending");
    let err = other.persist_intent(second).expect_err("unresolved");
    assert_eq!(err.kind(), demo_ports::PortErrorKind::Ambiguous);
    assert_eq!(other.recover(second), Ok(Recovery::Absent));
    assert_eq!(apply(&mut other, first), Ok(true));
    writer.persist_intent(second).expect("reconciled");
}

#[test]
fn missing_trigger_or_corrupted_digest_fails_closed() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("journal.db");
    let mut db = Journal::open(&path).expect("database");
    db.persist_intent(sample()).expect("persist");
    db.0.execute_batch("DROP TRIGGER immutable_intent; UPDATE intents SET digest=zeroblob(32);")
        .expect("inject fault");
    assert_eq!(db.recover(sample()), Err(CONFLICT));
    drop(db);
    assert!(Journal::open(&path).is_err());
}
