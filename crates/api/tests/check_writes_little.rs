//! What the check of a backup costs the disk (ADR 0016). Needs PostgreSQL via
//! `MADRASA_TEST_DATABASE_URL`.
//!
//! Alone in this file on purpose: it measures what the whole PostgreSQL server writes to
//! its write-ahead log, and tests of one file run side by side.
//!
//! What it holds: in the third 24-hour long-run test (v0.6.2) no request failed, but 1,180
//! answers took over 2 s, 186 sign-ins and sign-outs among them, the slowest 29.6 s. A
//! backup was then checked by restoring it into a database of its own: the whole school
//! was written to the disk a second time, through the write-ahead log that every sign-in
//! and every save of the school has to wait for. On a disk that is not fast, they waited.
//! The check now loads the backup into temporary tables, which are not logged at all.

use madrasa_api::backup::{verify_dump, Check};
use madrasa_api::AppState;
use madrasa_core::backup::archive;
use madrasa_db::testing::TestDb;

/// What a check may add to the write-ahead log, whatever the size of the school: the
/// making of its temporary tables (rows in PostgreSQL's own catalogue) and nothing of the
/// school's records. Measured: 4.6 to 6.2 MB (more when PostgreSQL has just done a
/// checkpoint and logs those catalogue pages whole once). A test restore that logs its
/// records writes more than the records themselves (measured on the check of 0.6.2:
/// 87.9 MB for these 40 MB).
const MOST_LOG: i64 = 24 * 1024 * 1024;

#[tokio::test]
async fn checking_a_backup_writes_none_of_its_records_to_the_write_ahead_log() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.pool.clone()).await.unwrap();
    // A school with 40 MB of records: an audit log of 120,000 lines (nothing refers to
    // it, as in a real school, where it is the longest table by far).
    let school: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO schools (id, name, code, city, academic_year_start_month, currency, country, time_zone, hlc)
         VALUES (gen_random_uuid(), 'Gulshan', 'KHI-MC', 'Karachi', 4, 'PKR', 'PK', 'Asia/Karachi', 'x')
         RETURNING id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO audit_log (id, school_id, action, entity, entity_id, new_value, hlc)
         SELECT gen_random_uuid(), $1, 'update', 'attendance_sheet', gen_random_uuid(),
                jsonb_build_object('note', repeat('marked at the office PC ', 10), 'n', n), 'x'
         FROM generate_series(1, 120000) n",
    )
    .bind(school)
    .execute(&state.pool)
    .await
    .unwrap();
    // The records as a backup seals them (compressed), and the rows of every table.
    let (plain, counts) = {
        let mut c = state.pool.acquire().await.unwrap();
        let mut plain = Vec::new();
        let counts = madrasa_db::backup::dump_into(&mut c, &mut plain)
            .await
            .unwrap();
        (plain, counts)
    };
    assert!(plain.len() > 40 * 1024 * 1024, "{} bytes", plain.len());
    let dump = archive::compress(&plain).unwrap();
    drop(plain);

    let before: String = sqlx::query_scalar("SELECT pg_current_wal_lsn()::text")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let check = verify_dump(state.clone(), dump, counts.clone()).await;
    let logged: i64 =
        sqlx::query_scalar("SELECT pg_wal_lsn_diff(pg_current_wal_lsn(), $1::pg_lsn)::bigint")
            .bind(&before)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    println!(
        "a check of {} records wrote {:.1} MB to the write-ahead log",
        counts.values().sum::<i64>(),
        logged as f64 / 1_048_576.0
    );
    assert!(matches!(check, Check::Verified(_)), "{check:?}");
    assert!(
        logged < MOST_LOG,
        "the check of a backup wrote {:.1} MB to the write-ahead log (at most {} MB): its records are being logged, and every sign-in waits behind them",
        logged as f64 / 1_048_576.0,
        MOST_LOG / 1_048_576
    );
    // And no database of its own beside the school's, as until 0.6.2.
    let beside: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_database WHERE datname LIKE left(current_database(), 40) || '\\_check\\_%'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(beside, 0);
    state.background.close().await;
}
