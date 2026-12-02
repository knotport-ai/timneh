use super::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("timneh-kit-sqlite-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn side(db: &Path, suffix: &str) -> PathBuf {
    Store::new(db).side(suffix)
}

/// A database with one table of `n` rows, in WAL mode when `wal`.
fn create(db: &Path, wal: bool, n: i64) -> Connection {
    let c = Connection::open(db).unwrap();
    let mode: String = c
        .query_row(
            &format!(
                "PRAGMA journal_mode = {}",
                if wal { "wal" } else { "delete" }
            ),
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(mode, if wal { "wal" } else { "delete" });
    c.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT NOT NULL)")
        .unwrap();
    for i in 0..n {
        c.execute("INSERT INTO t (v) VALUES (?1)", [format!("invented {i}")])
            .unwrap();
    }
    c
}

fn count(store: &Store) -> Result<i64, Problem> {
    store.read(|c| c.query_row("SELECT count(*) FROM t", [], |r| r.get(0)))
}

#[test]
fn uris() {
    assert_eq!(
        uri(Path::new("/a b/c?#%.db"), "mode=ro"),
        "file:///a%20b/c%3f%23%25.db?mode=ro"
    );
    assert_eq!(
        uri(Path::new("C:\\x\\y.db"), "mode=ro"),
        "file:///C:/x/y.db?mode=ro"
    );
    assert_eq!(
        uri(Path::new("/\u{4f60}.db"), "m=1"),
        "file:///%e4%bd%a0.db?m=1"
    );
}

#[test]
fn a_closed_wal_database_is_read_without_side_files() {
    let d = dir("closed");
    let db = d.join("a.db");
    drop(create(&db, true, 3));
    assert!(!side(&db, "-wal").exists() && !side(&db, "-shm").exists());
    let store = Store::new(&db);
    let before = store.stamp();
    assert_eq!(count(&store), Ok(3));
    assert!(!side(&db, "-wal").exists(), "no -wal is created");
    assert!(!side(&db, "-shm").exists(), "no -shm is created");
    assert_eq!(store.stamp(), before);
}

#[test]
fn an_open_write_transaction_does_not_stop_a_read() {
    let d = dir("writer");
    let db = d.join("a.db");
    let w = create(&db, true, 2);
    w.execute_batch("BEGIN IMMEDIATE; INSERT INTO t (v) VALUES ('uncommitted')")
        .unwrap();
    let store = Store::new(&db);
    assert_eq!(count(&store), Ok(2), "only what was committed");
    w.execute_batch("COMMIT").unwrap();
    assert_eq!(count(&store), Ok(3));
}

#[test]
fn side_files_left_behind_are_not_touched() {
    let d = dir("stale");
    let db = d.join("a.db");
    let w = create(&db, true, 4);
    w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    let shm = fs::read(side(&db, "-shm")).unwrap();
    drop(w);
    // As a program that stopped without its last close leaves them.
    fs::write(side(&db, "-wal"), b"").unwrap();
    fs::write(side(&db, "-shm"), &shm).unwrap();
    let store = Store::new(&db);
    let stamps = |s: &Store| {
        (
            s.stamp(),
            file_stamp(&side(&db, "-shm")),
            fs::read(side(&db, "-shm")).unwrap(),
        )
    };
    let before = stamps(&store);
    assert_eq!(count(&store), Ok(4));
    assert_eq!(
        stamps(&store),
        before,
        "nothing beside the database changed"
    );
}

#[test]
fn a_locked_database_fails_cleanly() {
    let d = dir("locked");
    let db = d.join("a.db");
    let w = create(&db, false, 1);
    w.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t (v) VALUES ('pending')")
        .unwrap();
    let store = Store::new(&db);
    let mut pauses = Vec::new();
    assert_eq!(
        store.read_with_backoff(
            |c| c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)),
            |delay| pauses.push(delay),
        ),
        Err(Problem::Busy)
    );
    assert_eq!(
        pauses,
        [50, 100, 200, 400, 400, 400, 400].map(Duration::from_millis)
    );
    let e: Error = Problem::Busy.into();
    assert_eq!(e.code, "source_busy");
    let mut pauses = Vec::new();
    assert_eq!(
        store.read_with_backoff(
            |c| c.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)),
            |delay| {
                pauses.push(delay);
                w.execute_batch("ROLLBACK").unwrap();
            },
        ),
        Ok(1)
    );
    assert_eq!(pauses, [Duration::from_millis(50)]);
    assert_eq!(
        store.read(|c| c.pragma_query_value(None, "busy_timeout", |r| r.get::<_, i64>(0))),
        Ok(0),
        "SQLite must leave lock waiting to the transaction retry loop"
    );
}

#[test]
fn missing_damaged_and_unexpected() {
    let d = dir("bad");
    let store = Store::new(d.join("none.db"));
    assert_eq!(count(&store), Err(Problem::Missing));
    assert!(!d.join("none.db").exists(), "nothing is created");
    fs::write(
        d.join("text.db"),
        "not a database, only invented words ".repeat(10),
    )
    .unwrap();
    assert!(matches!(
        count(&Store::new(d.join("text.db"))),
        Err(Problem::Unreadable(_))
    ));
    let db = d.join("other.db");
    drop(
        Connection::open(&db)
            .unwrap()
            .execute_batch("CREATE TABLE u (x)"),
    );
    match count(&Store::new(&db)) {
        Err(Problem::Unreadable(m)) => assert!(m.contains("tables or columns"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn watermark_wants_new_and_changed_rows() {
    let mut w = Watermark::new(10);
    assert!(w.wants("a", 0) && w.floor().is_none());
    w.note("a", 100);
    w.note("b", 105);
    assert!(!w.wants("a", 100) && !w.wants("b", 105));
    assert!(w.wants("a", 106), "a row changed again is wanted");
    assert!(w.wants("c", 96), "a late row within the margin is wanted");
    assert_eq!(w.floor(), Some(95));
    let text = w.encode().to_string();
    let mut back = Watermark::decode(Some(&serde_json::from_str(&text).unwrap()), 10).unwrap();
    assert_eq!(back, w);
    back.note("c", 200);
    back.encode();
    assert!(!back.wants("a", 100), "below the floor counts as read");
    assert!(back.wants("d", 190));
    let mut s = Watermark::new(10);
    s.start_at(50);
    assert!(!s.wants("x", 49) && s.wants("x", 50));
    assert!(Watermark::decode(Some(&json!({"s": [[0, "AAAAAAAA"]]})), 10).is_err());
    assert!(Watermark::decode(Some(&json!({"a": 1, "s": [[0, "short"]]})), 10).is_err());
    assert_eq!(Watermark::decode(None, 10).unwrap(), Watermark::new(10));
}

#[test]
fn watermark_stays_small() {
    let mut w = Watermark::new(1_000_000);
    for i in 0..(MAX_SEEN as i64 + 100) {
        w.note(&format!("row{i}"), i);
    }
    let v = w.encode();
    // About twenty characters a row when every row has its own time.
    assert!(v.to_string().len() < MAX_SEEN * 24 + 200);
    // The oldest were forgotten: the floor rose past them, never to read
    // them again; the rest are remembered.
    assert!(!w.wants("row0", 0));
    assert!(!w.wants("row99", 99));
    assert!(!w.wants(&format!("row{}", MAX_SEEN + 99), MAX_SEEN as i64 + 99));
    assert!(w.wants("new", MAX_SEEN as i64 + 100));
}
