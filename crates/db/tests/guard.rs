//! Migrations that can be taken back (ADR 0015 §3, `madrasa_db::guard`): a migration that
//! fails, a start cut short half-way, and a cut in the middle of putting things back all
//! leave the layout, the rows and their numbers exactly as they were.
//!
//! Needs PostgreSQL via `MADRASA_TEST_DATABASE_URL`; skipped otherwise.

use madrasa_core::hlc::Hlc;
use madrasa_core::password::hash_password;
use madrasa_db::guard::{self, NotUpdated, Outcome, Place, Step, WithoutRights};
use madrasa_db::testing::{replace_database, TestDb, ENV_VAR};
use madrasa_db::{schools, users, Actor, MIGRATOR};
use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::{Connection, PgConnection, SqlSafeStr};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The program's own migrations, and after them the ones a newer program would bring.
fn newer_program(extra: &[(i64, &str)]) -> Migrator {
    let mut all: Vec<Migration> = MIGRATOR.iter().cloned().collect();
    for (version, sql) in extra {
        all.push(Migration::new(
            *version,
            format!("test {version}").into(),
            MigrationType::Simple,
            sqlx::AssertSqlSafe(sql.to_string()).into_sql_str(),
            false,
        ));
    }
    Migrator::with_migrations(all)
}

/// A migration that does what real ones do, and none of it gently: a new table with rows,
/// a new column, and rows of an old table removed.
const CHANGES: &str = "
    CREATE TABLE update_test_things (id UUID PRIMARY KEY, name TEXT NOT NULL);
    INSERT INTO update_test_things VALUES (gen_random_uuid(), 'made by the update');
    ALTER TABLE schools ADD COLUMN update_test_note TEXT NOT NULL DEFAULT 'changed';
    UPDATE schools SET name = 'Renamed by the update';
    DELETE FROM sessions;
    DELETE FROM settings WHERE school_id IS NOT NULL;
";
/// A migration that stops half-way through the list.
const FAILS: &str = "
    CREATE TABLE update_test_never (id UUID PRIMARY KEY);
    SELECT 1 / 0;
";

/// A database with a school in it, at the program's own layout, nobody connected.
async fn a_school() -> Option<TestDb> {
    let db = TestDb::new().await?;
    let hlc = Hlc::new(0xabc);
    let mut conn = db.pool.acquire().await.unwrap();
    let school = schools::create(
        &mut conn,
        &hlc,
        Actor::SYSTEM,
        schools::NewSchool {
            name: "Test School".into(),
            code: "tst01".into(),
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
    for n in 0..5 {
        users::create(
            &mut conn,
            &hlc,
            Actor::system_for(school.id),
            users::NewUser {
                school_id: school.id,
                username: format!("user{n}"),
                full_name: format!("Test User {n}"),
                email: None,
                password_hash: hash_password("a-long-password").unwrap(),
            },
        )
        .await
        .unwrap();
    }
    drop(conn);
    db.pool.close().await;
    Some(db)
}

/// Everything "as it was" means: every column of every table, every table's row count, a
/// digest of the rows of the tables the test's migration touches, and the migrations
/// PostgreSQL has on record.
#[derive(Debug, PartialEq, Eq)]
struct Picture {
    columns: Vec<(String, String, String)>,
    counts: BTreeMap<String, i64>,
    rows: BTreeMap<String, String>,
    migrations: Vec<i64>,
}

async fn picture(url: &str) -> Picture {
    let mut c = PgConnection::connect(url).await.expect("connect");
    let columns: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, data_type::text
           FROM information_schema.columns WHERE table_schema = 'public'
          ORDER BY table_name, ordinal_position",
    )
    .fetch_all(&mut c)
    .await
    .unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
          WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(&mut c)
    .await
    .unwrap();
    let mut counts = BTreeMap::new();
    for table in &tables {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM \"{table}\""
        )))
        .fetch_one(&mut c)
        .await
        .unwrap();
        counts.insert(table.clone(), n);
    }
    let mut rows = BTreeMap::new();
    for table in ["schools", "users", "settings", "roles", "permissions"] {
        let digest: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT md5(string_agg(t::text, '|' ORDER BY t::text)) FROM \"{table}\" t"
        )))
        .fetch_one(&mut c)
        .await
        .unwrap();
        rows.insert(table.to_string(), digest.unwrap_or_default());
    }
    let migrations: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut c)
            .await
            .unwrap();
    c.close().await.ok();
    Picture {
        columns,
        counts,
        rows,
        migrations,
    }
}

async fn admin() -> PgConnection {
    PgConnection::connect(&std::env::var(ENV_VAR).unwrap())
        .await
        .expect("connect admin")
}

async fn database_exists(name: &str) -> bool {
    let mut a = admin().await;
    let found: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(name)
            .fetch_one(&mut a)
            .await
            .unwrap();
    a.close().await.ok();
    found
}

async fn sql(statement: String) {
    let mut a = admin().await;
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(&mut a)
        .await
        .expect("admin statement");
    a.close().await.ok();
}

/// Remove what a test may leave beside its database.
async fn tidy(db: TestDb) {
    let place = Place::parse(&db.url).unwrap();
    for name in [
        place.copy_name(),
        format!("{}_update_done", place.database()),
    ] {
        sql(format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)")).await;
    }
    db.cleanup().await;
}

type Heard = Arc<Mutex<Vec<Step>>>;

fn listener() -> (Heard, impl Fn(Step) + Send + Sync) {
    let heard: Heard = Arc::default();
    let into = heard.clone();
    (heard, move |step| into.lock().unwrap().push(step))
}

fn quiet(_: Step) {}

#[tokio::test]
async fn with_nothing_to_migrate_no_copy_is_made() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let before = picture(&db.url).await;
    let (heard, watch) = listener();
    let (pool, outcome) = guard::open(&db.url, &MIGRATOR, WithoutRights::Refuse, &watch)
        .await
        .expect("an ordinary start");
    assert!(matches!(outcome, Outcome::UpToDate), "{outcome:?}");
    assert!(heard.lock().unwrap().is_empty(), "nothing to tell");
    assert!(!database_exists(&place.copy_name()).await);
    pool.close().await;
    assert_eq!(picture(&db.url).await, before);
    tidy(db).await;
}

#[tokio::test]
async fn a_database_with_no_school_yet_is_migrated_without_a_copy() {
    let Some(db) = TestDb::empty().await else {
        return;
    };
    db.pool.close().await;
    let place = Place::parse(&db.url).unwrap();
    let (heard, watch) = listener();
    let (pool, outcome) = guard::open(&db.url, &MIGRATOR, WithoutRights::Refuse, &watch)
        .await
        .expect("a first start");
    assert!(matches!(outcome, Outcome::Fresh), "{outcome:?}");
    assert!(heard.lock().unwrap().is_empty());
    assert!(!database_exists(&place.copy_name()).await);
    let schools: i64 = sqlx::query_scalar("SELECT count(*) FROM schools")
        .fetch_one(&pool)
        .await
        .expect("the layout is there");
    assert_eq!(schools, 0);
    pool.close().await;
    tidy(db).await;
}

#[tokio::test]
async fn a_good_migration_keeps_its_copy_until_the_service_is_ready() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let newer = newer_program(&[(9001, CHANGES)]);
    let (heard, watch) = listener();
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &watch)
        .await
        .expect("the update");
    let Outcome::Migrated(kept) = outcome else {
        panic!("a copy was to be kept: {outcome:?}");
    };
    assert_eq!(
        *heard.lock().unwrap(),
        vec![
            Step::Copying {
                pending: vec![9001]
            },
            Step::Migrating {
                pending: vec![9001]
            },
            Step::Migrated
        ]
    );
    // Migrated, and the way back is still there.
    let made: String = sqlx::query_scalar("SELECT name FROM update_test_things")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(made, "made by the update");
    assert!(database_exists(&place.copy_name()).await);
    assert!(guard::cut_short(&place).await.unwrap());

    kept.ready().await.expect("ready");
    assert!(!database_exists(&place.copy_name()).await);
    assert!(!database_exists(&format!("{}_update_done", place.database())).await);
    assert!(!guard::cut_short(&place).await.unwrap());
    // The live database was not touched by letting the copy go.
    let name: String = sqlx::query_scalar("SELECT name FROM schools")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, "Renamed by the update");
    pool.close().await;

    // The next start has nothing to do and nothing to put back.
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::UpToDate));
    pool.close().await;
    tidy(db).await;
}

#[tokio::test]
async fn a_migration_that_fails_leaves_layout_rows_and_counts_as_they_were() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let before = picture(&db.url).await;
    assert_eq!(before.counts["schools"], 1);
    assert_eq!(before.counts["users"], 5);

    // The first migration goes through and is committed (rows deleted, a column added);
    // the second fails. Without the copy the database would be left between two versions.
    let newer = newer_program(&[(9001, CHANGES), (9002, FAILS)]);
    let (heard, watch) = listener();
    let refused = guard::open(&db.url, &newer, WithoutRights::Refuse, &watch)
        .await
        .expect_err("the update must not go through");
    let NotUpdated::PutBack { reason } = &refused else {
        panic!("put back was expected: {refused:?}");
    };
    assert!(reason.contains("division by zero"), "{reason}");
    assert!(
        refused.to_string().contains("put back as they were"),
        "{refused}"
    );
    {
        let heard = heard.lock().unwrap();
        assert_eq!(heard.len(), 3, "{heard:?}");
        assert!(matches!(heard[0], Step::Copying { .. }));
        assert!(matches!(heard[1], Step::Migrating { .. }));
        assert!(matches!(heard[2], Step::PuttingBack { .. }));
    }

    let after = picture(&db.url).await;
    assert_eq!(
        after, before,
        "layout, rows and counts are as before the update"
    );
    assert!(!after.counts.contains_key("update_test_things"));
    assert!(!after.migrations.contains(&9001));
    assert!(
        !database_exists(&place.copy_name()).await,
        "the copy took the database's place"
    );

    // The program the school had starts on it as if nothing had happened.
    let (pool, outcome) = guard::open(&db.url, &MIGRATOR, WithoutRights::Refuse, &quiet)
        .await
        .expect("the previous program");
    assert!(matches!(outcome, Outcome::UpToDate));
    pool.close().await;
    tidy(db).await;
}

#[tokio::test]
async fn a_start_cut_short_half_way_is_undone_by_the_next_start() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let before = picture(&db.url).await;
    let newer = newer_program(&[(9001, CHANGES)]);

    // The new program migrates, and the power goes before it can say "ready".
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Migrated(_)));
    pool.close().await;
    drop(outcome);
    assert_ne!(picture(&db.url).await, before, "the database is migrated");
    assert!(guard::cut_short(&place).await.unwrap());

    // The new program starts again: the records go back, and this start does not try a
    // second time by itself.
    let (heard, watch) = listener();
    let refused = guard::open(&db.url, &newer, WithoutRights::Refuse, &watch)
        .await
        .expect_err("one start, one outcome");
    assert!(matches!(refused, NotUpdated::CutShort), "{refused:?}");
    assert_eq!(*heard.lock().unwrap(), vec![Step::PuttingBackCutShort]);
    assert_eq!(picture(&db.url).await, before);
    assert!(!guard::cut_short(&place).await.unwrap());

    // A start after that is a fresh attempt, with a fresh copy.
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Migrated(_)));
    pool.close().await;
    drop(outcome);

    // And when it is the previous program that starts after a cut (it was put back, or
    // never replaced), it puts the records back and simply runs.
    let (heard, watch) = listener();
    let (pool, outcome) = guard::open(&db.url, &MIGRATOR, WithoutRights::Refuse, &watch)
        .await
        .expect("the previous program runs");
    assert!(matches!(outcome, Outcome::UpToDate), "{outcome:?}");
    assert_eq!(*heard.lock().unwrap(), vec![Step::PuttingBackCutShort]);
    pool.close().await;
    assert_eq!(picture(&db.url).await, before);
    tidy(db).await;
}

#[tokio::test]
async fn a_cut_in_the_middle_of_putting_back_is_finished_by_the_next_start() {
    for bundled_database_made_an_empty_one in [false, true] {
        let Some(db) = a_school().await else { return };
        let place = Place::parse(&db.url).unwrap();
        let before = picture(&db.url).await;
        let newer = newer_program(&[(9001, CHANGES)]);
        let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
            .await
            .unwrap();
        pool.close().await;
        drop(outcome);

        // Putting back is two steps. The power goes between them: the half-migrated
        // database is gone and the copy has not taken its name yet.
        sql(format!(
            "DROP DATABASE \"{}\" WITH (FORCE)",
            place.database()
        ))
        .await;
        if bundled_database_made_an_empty_one {
            // The bundled PostgreSQL makes the database when it finds none at its start.
            sql(format!("CREATE DATABASE \"{}\"", place.database())).await;
        }

        let (pool, outcome) = guard::open(&db.url, &MIGRATOR, WithoutRights::Refuse, &quiet)
            .await
            .expect("the next start finishes the job");
        assert!(matches!(outcome, Outcome::UpToDate), "{outcome:?}");
        pool.close().await;
        assert_eq!(picture(&db.url).await, before);
        assert!(!database_exists(&place.copy_name()).await);
        tidy(db).await;
    }
}

#[tokio::test]
async fn a_copy_that_was_let_go_is_never_put_back() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let newer = newer_program(&[(9001, CHANGES)]);
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Migrated(_)));
    drop(outcome);
    // "Ready" was said (the rename), and the power went before the copy was removed.
    let done = format!("{}_update_done", place.database());
    sql(format!(
        "ALTER DATABASE \"{}\" RENAME TO \"{done}\"",
        place.copy_name()
    ))
    .await;
    // The school worked a day on the new version.
    sqlx::query("INSERT INTO update_test_things VALUES (gen_random_uuid(), 'a day of work')")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let (heard, watch) = listener();
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &watch)
        .await
        .expect("an ordinary start");
    assert!(matches!(outcome, Outcome::UpToDate), "{outcome:?}");
    assert!(heard.lock().unwrap().is_empty(), "nothing was put back");
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM update_test_things WHERE name = 'a day of work'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kept, 1, "the day's work is there");
    pool.close().await;
    assert!(
        !database_exists(&done).await,
        "the leftover copy is removed"
    );
    tidy(db).await;
}

#[tokio::test]
async fn when_the_service_does_not_come_up_the_copy_is_put_back() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let before = picture(&db.url).await;
    let newer = newer_program(&[(9001, CHANGES)]);
    let (pool, outcome) = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .unwrap();
    let Outcome::Migrated(kept) = outcome else {
        panic!("{outcome:?}")
    };
    // The migrations ran, then something else stopped the start (a port, a certificate).
    pool.close().await;
    kept.put_back().await.expect("put back");
    assert_eq!(picture(&db.url).await, before);
    assert!(!database_exists(&place.copy_name()).await);
    tidy(db).await;
}

#[tokio::test]
async fn no_copy_means_no_migration() {
    let Some(db) = a_school().await else { return };
    let place = Place::parse(&db.url).unwrap();
    let before = picture(&db.url).await;
    let newer = newer_program(&[(9001, CHANGES)]);

    // PostgreSQL copies only a database nobody else is connected to.
    let mut someone_else = PgConnection::connect(&db.url).await.unwrap();
    let refused = guard::open(&db.url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .expect_err("no copy, no update");
    let NotUpdated::NoCopy { reason } = &refused else {
        panic!("{refused:?}")
    };
    assert_eq!(reason, "another program is connected to the database");
    assert!(refused.to_string().contains("nothing was changed"));
    let untouched: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('public.update_test_things')::text")
            .fetch_one(&mut someone_else)
            .await
            .unwrap();
    assert_eq!(untouched, None);
    someone_else.close().await.ok();
    assert_eq!(picture(&db.url).await, before);
    assert!(!database_exists(&place.copy_name()).await);
    tidy(db).await;
}

/// An account that owns its database but may not create another (an external database
/// someone else keeps): the bundled database's rule refuses, the external one's goes on
/// without a copy and says so.
#[tokio::test]
async fn an_account_that_may_not_create_a_database() {
    let Ok(admin_url) = std::env::var(ENV_VAR) else {
        eprintln!("skipping: {ENV_VAR} is not set");
        return;
    };
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let role = format!("madrasa_plain_{tag}");
    let database = format!("madrasa_test_{tag}");
    sql(format!(
        "CREATE ROLE \"{role}\" LOGIN PASSWORD 'only-for-this-test' NOCREATEDB"
    ))
    .await;
    sql(format!("CREATE DATABASE \"{database}\" OWNER \"{role}\"")).await;
    // The same server, as that account.
    let scheme_end = admin_url.find("://").unwrap() + 3;
    let host = admin_url[scheme_end..]
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(&admin_url[scheme_end..]);
    let url = replace_database(
        &format!(
            "{}{role}:only-for-this-test@{host}",
            &admin_url[..scheme_end]
        ),
        &database,
    );
    let place = Place::parse(&url).unwrap();

    // The account sets its school up (no copy: nothing to protect yet).
    let (pool, outcome) = guard::open(&url, &MIGRATOR, WithoutRights::Refuse, &quiet)
        .await
        .expect("a first start as a plain account");
    assert!(matches!(outcome, Outcome::Fresh), "{outcome:?}");
    {
        let mut conn = pool.acquire().await.unwrap();
        // Asked beforehand, the answer is the one the copy would meet.
        assert!(!guard::may_copy(&mut conn).await.unwrap());
        let mut admin = sqlx::PgConnection::connect(&admin_url).await.unwrap();
        assert!(guard::may_copy(&mut admin).await.unwrap());
        admin.close().await.ok();
        schools::create(
            &mut conn,
            &Hlc::new(0xabc),
            Actor::SYSTEM,
            schools::NewSchool {
                name: "Test School".into(),
                code: "tst01".into(),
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
    }
    pool.close().await;
    let before = picture(&url).await;
    let newer = newer_program(&[(9001, CHANGES)]);

    let refused = guard::open(&url, &newer, WithoutRights::Refuse, &quiet)
        .await
        .expect_err("the bundled database's rule: no copy, no update");
    let NotUpdated::NoCopy { reason } = &refused else {
        panic!("{refused:?}")
    };
    assert!(reason.contains("may not create a database"), "{reason}");
    assert_eq!(picture(&url).await, before);

    let (pool, outcome) = guard::open(&url, &newer, WithoutRights::Proceed, &quiet)
        .await
        .expect("an external database goes on");
    let Outcome::Unguarded { why } = &outcome else {
        panic!("{outcome:?}")
    };
    assert!(why.contains("no copy was made"), "{why}");
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM update_test_things")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(made, 1);
    pool.close().await;
    assert!(!database_exists(&place.copy_name()).await);

    sql(format!(
        "DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)"
    ))
    .await;
    sql(format!("DROP ROLE IF EXISTS \"{role}\"")).await;
}

#[test]
fn the_place_never_shows_its_password() {
    let place = Place::parse("postgres://someone:a-secret-word@db.example:5432/school").unwrap();
    assert_eq!(place.database(), "school");
    assert_eq!(place.copy_name(), "school_before_update");
    let shown = format!("{place:?}");
    assert!(!shown.contains("a-secret-word"), "{shown}");
}
