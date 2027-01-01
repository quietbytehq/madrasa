//! M1 stage 5: dump and restore. Needs PostgreSQL via `MADRASA_TEST_DATABASE_URL`.

use madrasa_core::hlc::Hlc;
use madrasa_core::password::hash_password;
use madrasa_db::testing::TestDb;
use madrasa_db::{academics, audit, backup, schools, test_db, users, Actor, DbError};
use uuid::Uuid;

fn hlc() -> Hlc {
    Hlc::new(17)
}

async fn seed(pool: &madrasa_db::PgPool) -> (Uuid, Uuid) {
    let mut c = pool.acquire().await.unwrap();
    let school = schools::create(
        &mut c,
        &hlc(),
        Actor::SYSTEM,
        schools::NewSchool {
            name: "Gulshan".into(),
            code: "KHI-MC".into(),
            city: "Karachi".into(),
            is_demo: false,
            academic_year_start_month: 4,
            currency: "PKR".into(),
            country: "PK".into(),
            time_zone: "Asia/Karachi".into(),
        },
    )
    .await
    .unwrap();
    let actor = Actor::system_for(school.id);
    let admin = users::create(
        &mut c,
        &hlc(),
        actor,
        users::NewUser {
            school_id: school.id,
            username: "admin".into(),
            full_name: "Admin".into(),
            email: None,
            password_hash: hash_password("admin-password-1").unwrap(),
        },
    )
    .await
    .unwrap();
    academics::create_class(&mut c, &hlc(), actor, school.id, "1", 1)
        .await
        .unwrap();
    (school.id, admin.id)
}

#[tokio::test]
async fn tables_are_ordered_parents_first_and_dump_round_trips() {
    let db: TestDb = test_db!();
    let (school_id, admin) = seed(&db.pool).await;
    let mut c = db.pool.acquire().await.unwrap();
    let order = backup::table_order(&mut c).await.unwrap();
    let pos = |name: &str| order.iter().position(|t| t == name).unwrap();
    assert!(pos("schools") < pos("users"));
    assert!(pos("students") < pos("enrollments"));
    assert!(pos("sections") < pos("enrollments"));
    assert!(pos("fee_vouchers") < pos("fee_receipts"));
    assert!(pos("mark_sheets") < pos("marks"));
    assert!(!order.iter().any(|t| t == "_sqlx_migrations"));
    let versions = backup::migration_versions(&mut c).await.unwrap();
    assert_eq!(versions.len(), 34);
    backup::check_schema(&versions, &versions).unwrap();
    assert!(matches!(
        backup::check_schema(&versions, &versions[..13]),
        Err(DbError::Conflict(_))
    ));

    let before = backup::record_counts(&mut c).await.unwrap();
    assert_eq!((before["schools"], before["users"]), (1, 1));
    let dump = backup::dump(&mut c).await.unwrap();
    assert!(dump.len() > 200);

    // Change the database after the dump, then restore and expect the dump's state.
    let actor = Actor::user(admin, school_id);
    academics::create_class(&mut c, &hlc(), actor, school_id, "2", 2)
        .await
        .unwrap();
    users::create(
        &mut c,
        &hlc(),
        actor,
        users::NewUser {
            school_id,
            username: "extra".into(),
            full_name: "Extra".into(),
            email: None,
            password_hash: hash_password("user-password-1").unwrap(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        academics::list_classes(&mut c, school_id)
            .await
            .unwrap()
            .len(),
        2
    );
    let audit_before = audit::list_recent(&mut c, Some(school_id), 100)
        .await
        .unwrap()
        .len();

    let report = backup::restore(&mut c, &dump).await.unwrap();
    assert!(report.tables >= 30);
    assert!(report.rows > 0);
    assert_eq!(
        academics::list_classes(&mut c, school_id)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(users::find_by_username(&mut c, school_id, "extra")
        .await
        .unwrap()
        .is_none());
    let after = backup::record_counts(&mut c).await.unwrap();
    assert_eq!(after, before, "counts match the dump");
    // The audit log is restored too (it is part of the data), and still append-only after.
    let audit_after = audit::list_recent(&mut c, Some(school_id), 100)
        .await
        .unwrap()
        .len();
    assert!(audit_after < audit_before);
    let res = sqlx::query("DELETE FROM audit_log").execute(&mut *c).await;
    assert!(res.is_err(), "triggers are re-enabled after the restore");
    // Restoring the same dump again is idempotent.
    let again = backup::restore(&mut c, &dump).await.unwrap();
    assert_eq!(again, report);
    // A big table is written as several records (here: every few rows), and comes back the
    // same. The counts are taken in the dump's own snapshot, for every table.
    let everything = backup::table_counts(&mut c).await.unwrap();
    let mut pieces = Vec::new();
    let counted = backup::dump_segmented(&mut c, &mut pieces, 64)
        .await
        .unwrap();
    assert_eq!(counted, everything);
    assert!(counted.len() > 50 && counted["audit_log"] > 1);
    assert!(
        pieces.len() > dump.len(),
        "more records, so more headings: {} vs {}",
        pieces.len(),
        dump.len()
    );
    let from_pieces = backup::restore(&mut c, &pieces).await.unwrap();
    assert_eq!(
        (from_pieces.tables, from_pieces.rows),
        (report.tables, report.rows)
    );
    assert_eq!(backup::table_counts(&mut c).await.unwrap(), everything);
    // Garbage and a truncated dump are refused before anything is touched.
    assert!(matches!(
        backup::restore(&mut c, b"not a dump").await,
        Err(DbError::Conflict(_))
    ));
    assert!(matches!(
        backup::restore(&mut c, &dump[..dump.len() / 2]).await,
        Err(DbError::Conflict(_))
    ));
    assert!(matches!(
        backup::restore(&mut c, &pieces[..pieces.len() - 3]).await,
        Err(DbError::Conflict(_))
    ));
    // Cut exactly between two records, where what is left reads like a whole, shorter
    // dump: the end marker (four bytes and the count of records) is missing, so it is
    // refused too. Without the marker such a dump restored "successfully" with the later
    // tables empty.
    for whole in [&dump, &pieces] {
        assert!(matches!(
            backup::restore(&mut c, &whole[..whole.len() - 12]).await,
            Err(DbError::Conflict(_))
        ));
    }
    // A marker that counts fewer records than came before it is not believed either.
    let mut miscounted = dump.clone();
    let at = miscounted.len() - 1;
    miscounted[at] = miscounted[at].wrapping_add(1);
    assert!(matches!(
        backup::restore(&mut c, &miscounted).await,
        Err(DbError::Conflict(_))
    ));
    assert_eq!(
        academics::list_classes(&mut c, school_id)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn run_history_and_audit() {
    let db: TestDb = test_db!();
    let (school_id, admin) = seed(&db.pool).await;
    let mut c = db.pool.acquire().await.unwrap();
    let actor = Actor::user(admin, school_id);
    assert!(backup::last_ok_run(&mut c, school_id)
        .await
        .unwrap()
        .is_none());
    let run = backup::start_run(&mut c, &hlc(), actor, school_id, "manual")
        .await
        .unwrap();
    assert_eq!(run.status, "running");
    let done = backup::finish_run(
        &mut c,
        &hlc(),
        actor,
        run.id,
        Ok(("/tmp/x.mbk".into(), 1234)),
    )
    .await
    .unwrap();
    assert_eq!((done.status.as_str(), done.file_size), ("ok", Some(1234)));
    let failed = backup::start_run(
        &mut c,
        &hlc(),
        Actor::system_for(school_id),
        school_id,
        "scheduled",
    )
    .await
    .unwrap();
    backup::finish_run(
        &mut c,
        &hlc(),
        Actor::system_for(school_id),
        failed.id,
        Err("disk full".into()),
    )
    .await
    .unwrap();
    let last = backup::last_ok_run(&mut c, school_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(last.id, done.id);
    let recent = backup::recent_runs(&mut c, school_id, 10).await.unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].error.as_deref(), Some("disk full"));
    let trail: Vec<String> = audit::list_recent(&mut c, Some(school_id), 10)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.entity == "backup")
        .map(|e| e.action)
        .collect();
    assert_eq!(
        trail,
        ["backup", "backup", "backup", "backup"],
        "start and finish of both runs"
    );
    assert_eq!(backup::fail_stale_runs(&mut c, &hlc()).await.unwrap(), 0);
}

/// What a test restore does between two pieces: here it looks, from another connection,
/// at the locks the test restore holds on the school's own tables at that moment.
struct Watching {
    pool: madrasa_db::PgPool,
    pid: i32,
    pieces: usize,
    most_locks: i64,
}

impl backup::Between for Watching {
    fn piece_done(&mut self) -> futures_util::future::BoxFuture<'_, ()> {
        Box::pin(async move {
            self.pieces += 1;
            let held: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks l
                 JOIN pg_class c ON c.oid = l.relation
                 JOIN pg_namespace n ON n.oid = c.relnamespace
                 WHERE l.pid = $1 AND n.nspname = 'public' AND c.relkind = 'r'",
            )
            .bind(self.pid)
            .fetch_one(&self.pool)
            .await
            .unwrap();
            self.most_locks = self.most_locks.max(held);
        })
    }
}

/// Everything of the school's tables that a test restore could change, in one value.
async fn fingerprint(c: &mut sqlx::PgConnection) -> (backup::TableCounts, String, i64) {
    let counts = backup::table_counts(&mut *c).await.unwrap();
    let audit: String = sqlx::query_scalar(
        "SELECT md5(string_agg(md5(t::text), '' ORDER BY t.id)) FROM audit_log t",
    )
    .fetch_one(&mut *c)
    .await
    .unwrap();
    let relations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public'",
    )
    .fetch_one(&mut *c)
    .await
    .unwrap();
    (counts, audit, relations)
}

/// The check of a backup (ADR 0016): the dump is loaded into temporary copies of the
/// tables and counted. It counts every row, it changes nothing, it leaves nothing behind,
/// it holds no lock on the school's tables while it loads, and it refuses what a restore
/// would refuse.
#[tokio::test]
async fn a_test_restore_counts_every_row_and_changes_nothing() {
    use sqlx::Connection;
    let db: TestDb = test_db!();
    let (school_id, admin) = seed(&db.pool).await;
    let mut c = db.pool.acquire().await.unwrap();
    // A table that nothing refers to, three times as long as a test restore holds at a
    // time (4 MB), with line breaks and tabs inside its values: they must not be taken
    // for the end of a row where the table is cut.
    sqlx::query(
        "INSERT INTO audit_log (id, school_id, actor_user_id, action, entity, entity_id, new_value, hlc)
         SELECT gen_random_uuid(), $1, $2, 'update', E'a line\\nand\\tanother\\\\', gen_random_uuid(),
                jsonb_build_object('note', repeat('x', 240), 'n', g), 'x'
         FROM generate_series(1, 40000) g",
    )
    .bind(school_id)
    .bind(admin)
    .execute(&mut *c)
    .await
    .unwrap();
    let before = fingerprint(&mut c).await;
    assert!(before.0["audit_log"] > 40_000 && before.0.len() > 50);
    let dump = backup::dump(&mut c).await.unwrap();
    assert!(dump.len() > 12 * 1024 * 1024, "{} bytes", dump.len());

    // On a connection of its own, as the server does it.
    let mut own = sqlx::PgConnection::connect(&db.url).await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut own)
        .await
        .unwrap();
    let mut watching = Watching {
        pool: db.pool.clone(),
        pid,
        pieces: 0,
        most_locks: 0,
    };
    let found = backup::test_restore(&mut own, &dump[..], &mut watching)
        .await
        .unwrap();
    assert_eq!(found, before.0, "every row of every table arrived");
    assert!(watching.pieces >= 12, "{} pieces", watching.pieces);
    assert_eq!(
        watching.most_locks, 0,
        "a test restore held a lock on the school's tables while it loaded"
    );
    // Nothing is left of it, and nothing of the school's has changed.
    let temporary: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_class WHERE relpersistence = 't'")
            .fetch_one(&mut own)
            .await
            .unwrap();
    assert_eq!(temporary, 0, "temporary tables were left behind");
    assert_eq!(fingerprint(&mut c).await, before);
    // The same connection can do it again (the server never does; a second school on the
    // same PostgreSQL is another database and another connection).
    assert_eq!(
        backup::test_restore(&mut own, &dump[..], &mut ())
            .await
            .unwrap(),
        before.0
    );

    // What a restore refuses, a test restore refuses: garbage, and a dump that stops
    // early, also exactly between two records.
    for damaged in [
        &b"not a dump"[..],
        &dump[..dump.len() / 2],
        &dump[..dump.len() - 12],
    ] {
        assert!(matches!(
            backup::test_restore(&mut own, damaged, &mut ()).await,
            Err(DbError::Conflict(_))
        ));
    }
    // A dump in which a row refers to a row that is not there. Such a dump cannot be made
    // from a sound database, so the database is made unsound for a moment: with the
    // checks of foreign keys switched off, the admin is moved to a school that does not
    // exist, dumped, and moved back.
    sqlx::raw_sql("SET session_replication_role = replica")
        .execute(&mut *c)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET school_id = gen_random_uuid() WHERE id = $1")
        .bind(admin)
        .execute(&mut *c)
        .await
        .unwrap();
    let orphaned = backup::dump(&mut c).await.unwrap();
    sqlx::query("UPDATE users SET school_id = $2 WHERE id = $1")
        .bind(admin)
        .bind(school_id)
        .execute(&mut *c)
        .await
        .unwrap();
    sqlx::raw_sql("SET session_replication_role = origin")
        .execute(&mut *c)
        .await
        .unwrap();
    match backup::test_restore(&mut own, &orphaned[..], &mut ()).await {
        Err(DbError::Sqlx(e)) => assert_eq!(
            e.as_database_error().and_then(|d| d.code()).as_deref(),
            Some("23503"),
            "{e}"
        ),
        other => panic!("a row that refers to nothing was accepted: {other:?}"),
    }
    // The same admin twice: the primary key of a table that others refer to.
    let mut doubled = Vec::new();
    {
        // The dump is a list of records (table, columns, data); the users' record is
        // written out with its one row twice.
        let needle = b"users";
        let at = dump
            .windows(4 + needle.len())
            .position(|w| w[..4] == (needle.len() as u32).to_be_bytes() && &w[4..] == needle)
            .expect("the users table is in the dump");
        let cols_len = u32::from_be_bytes(dump[at + 9..at + 13].try_into().unwrap()) as usize;
        let len_at = at + 13 + cols_len;
        let len = u64::from_be_bytes(dump[len_at..len_at + 8].try_into().unwrap()) as usize;
        let data = &dump[len_at + 8..len_at + 8 + len];
        doubled.extend_from_slice(&dump[..len_at]);
        doubled.extend_from_slice(&((len * 2) as u64).to_be_bytes());
        doubled.extend_from_slice(data);
        doubled.extend_from_slice(data);
        doubled.extend_from_slice(&dump[len_at + 8 + len..]);
    }
    match backup::test_restore(&mut own, &doubled[..], &mut ()).await {
        Err(DbError::Sqlx(e)) => assert_eq!(
            e.as_database_error().and_then(|d| d.code()).as_deref(),
            Some("23505"),
            "{e}"
        ),
        other => panic!("the same row twice was accepted: {other:?}"),
    }
    // After all of that, still nothing of the school's has changed.
    assert_eq!(fingerprint(&mut c).await, before);
    own.close().await.unwrap();
}
