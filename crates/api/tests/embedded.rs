//! The bundled PostgreSQL (the all-in-one install): what it leaves on disk is private to the
//! user, and stopping Madrasa shuts it down cleanly. Both were found wanting when v0.5.0 was
//! tested: `pg/.pgpass` held the database password readable by every account, and nothing
//! showed that closing the server PC's window stopped the database properly.
#![cfg(feature = "embedded-postgres")]

use std::path::{Path, PathBuf};

use madrasa_api::bootstrap::{Database, DatabaseSource};
use madrasa_api::private;

/// PostgreSQL refuses to run as root; the build machines and schools do not, some test
/// sandboxes do.
fn running_as_root() -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self")
            .map(|m| m.uid() == 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        } else if path.file_stem().and_then(|s| s.to_str()) == Some(name) {
            return Some(path);
        }
    }
    None
}

/// What PostgreSQL itself says about how the cluster was left.
fn cluster_state(data_dir: &Path) -> String {
    let tool = find(&data_dir.join("pg").join("bin"), "pg_controldata").expect("pg_controldata");
    let out = std::process::Command::new(tool)
        .arg("-D")
        .arg(data_dir.join("pg").join("data"))
        .env("LC_ALL", "C")
        .output()
        .expect("run pg_controldata");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.starts_with("Database cluster state"))
        .map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string())
        .unwrap_or_default()
}

fn port(data_dir: &Path) -> u16 {
    std::fs::read_to_string(data_dir.join("pg").join("data").join("postmaster.pid"))
        .expect("postmaster.pid")
        .lines()
        .nth(3)
        .and_then(|l| l.trim().parse().ok())
        .expect("the port in postmaster.pid")
}

#[tokio::test]
async fn the_bundled_database_keeps_its_files_private_and_stops_cleanly() {
    if running_as_root() {
        eprintln!("skipped: PostgreSQL does not run as root");
        return;
    }
    let dir = std::env::temp_dir().join(format!("madrasa-embedded-{}", uuid::Uuid::now_v7()));
    let pid_file = dir.join("pg").join("data").join("postmaster.pid");

    // ---- a fresh install ---------------------------------------------------------------
    let db = Database::open(DatabaseSource::Embedded {
        data_dir: dir.clone(),
    })
    .await
    .expect("the bundled database starts");
    sqlx::query("CREATE TABLE kept (note text)")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO kept VALUES ('written before the stop')")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(pid_file.exists(), "running");
    let listening = port(&dir);
    assert!(std::net::TcpStream::connect(("127.0.0.1", listening)).is_ok());
    assert!(
        !dir.join("pg").join(".pgpass").exists(),
        "no second copy of the database password"
    );
    assert_eq!(
        private::exposed(&dir),
        Vec::<PathBuf>::new(),
        "nothing in the data folder is open to other accounts"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("pg").join("password")), 0o600);
        assert_eq!(mode(&dir.join("pg").join("data")), 0o700);
    }

    // ---- closing Madrasa: the database is shut down, not cut off ------------------------
    db.shutdown().await;
    assert!(!pid_file.exists(), "a clean stop removes postmaster.pid");
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", listening)).is_err(),
        "nothing listens any more"
    );
    assert_eq!(
        cluster_state(&dir),
        "shut down",
        "PostgreSQL's own word for it"
    );

    // ---- an install made by v0.5.0 or earlier is put right at the next start -----------
    std::fs::write(
        dir.join("pg").join(".pgpass"),
        "the old world-readable copy",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (p, mode) in [
            (dir.clone(), 0o755),
            (dir.join("pg"), 0o755),
            (dir.join("pg").join(".pgpass"), 0o644),
        ] {
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        assert!(!private::exposed(&dir).is_empty(), "as v0.5.0 left it");
    }
    let db = Database::open(DatabaseSource::Embedded {
        data_dir: dir.clone(),
    })
    .await
    .expect("it starts again");
    assert!(
        !dir.join("pg").join(".pgpass").exists(),
        "the old copy is gone"
    );
    assert_eq!(private::exposed(&dir), Vec::<PathBuf>::new());
    let (note,): (String,) = sqlx::query_as("SELECT note FROM kept")
        .fetch_one(&db.pool)
        .await
        .expect("what was written before the stop is there");
    assert_eq!(note, "written before the stop");
    db.shutdown().await;
    assert_eq!(cluster_state(&dir), "shut down");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- an update on the bundled database (ADR 0015 §3) ----------------------------------------

use madrasa_api::bootstrap::NotUpdated;
use madrasa_api::updates::journal::{self, EndedAs};
use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::SqlSafeStr;

/// The program's own migrations, and after them what a newer program would bring.
fn newer_program(extra: &[(i64, &str)]) -> Migrator {
    let mut all: Vec<Migration> = madrasa_db::MIGRATOR.iter().cloned().collect();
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

const NEWER: &str = "99.0.0";
const CHANGES: &str = "
    CREATE TABLE update_test_things (id UUID PRIMARY KEY, name TEXT NOT NULL);
    UPDATE schools SET name = 'Renamed by the update';
";
const FAILS: &str = "SELECT 1 / 0;";

/// The school's name, whether the newer program's table is there, and how many databases
/// the guard has left beside the school's.
async fn as_found(pool: &sqlx::PgPool) -> (String, bool, i64) {
    let name: String = sqlx::query_scalar("SELECT name FROM schools")
        .fetch_one(pool)
        .await
        .unwrap();
    let table: bool =
        sqlx::query_scalar("SELECT to_regclass('public.update_test_things') IS NOT NULL")
            .fetch_one(pool)
            .await
            .unwrap();
    let copies: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_database WHERE datname IN ('madrasa_before_update', 'madrasa_update_done')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (name, table, copies)
}

/// The all-in-one install is where most schools' records are. The guard copies the
/// database inside the bundled server, and puts it back there: shown here on the real
/// thing, with a newer program whose migration fails and one whose migrations go through.
#[tokio::test]
async fn an_update_on_the_bundled_database_can_be_taken_back() {
    if running_as_root() {
        eprintln!("skipped: PostgreSQL does not run as root");
        return;
    }
    let dir = std::env::temp_dir().join(format!("madrasa-embedded-{}", uuid::Uuid::now_v7()));
    let pid_file = dir.join("pg").join("data").join("postmaster.pid");
    let folder = journal::folder(&dir);
    let source = || DatabaseSource::Embedded {
        data_dir: dir.clone(),
    };

    // ---- a school on this version -------------------------------------------------------
    let db = Database::open(source()).await.expect("a fresh install");
    {
        let mut c = db.pool.acquire().await.unwrap();
        madrasa_db::schools::create(
            &mut c,
            &madrasa_core::hlc::Hlc::new(0xabc),
            madrasa_db::Actor::SYSTEM,
            madrasa_db::schools::NewSchool {
                name: "Gulshan".into(),
                code: "khi01".into(),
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
    assert_eq!(as_found(&db.pool).await, ("Gulshan".into(), false, 0));
    db.shutdown().await;

    // ---- a newer program whose second migration fails ----------------------------------
    let failed = Database::open_held_with(
        source(),
        &newer_program(&[(9001, CHANGES), (9002, FAILS)]),
        folder.clone(),
        NEWER,
    )
    .await
    .err()
    .expect("the newer program must not come up");
    let message = failed
        .downcast_ref::<NotUpdated>()
        .expect("said as an update that did not happen")
        .to_string();
    assert!(message.contains("division by zero"), "{message}");
    assert!(
        message.contains("put back exactly as they were before the update"),
        "{message}"
    );
    assert!(
        !pid_file.exists(),
        "the bundled database is stopped again, not left running"
    );
    assert_eq!(cluster_state(&dir), "shut down");
    assert_eq!(
        journal::load(&folder).outcome.unwrap().result,
        EndedAs::PutBack
    );

    // ---- this version starts on the records as if nothing had been tried ---------------
    let db = Database::open(source()).await.expect("this version again");
    assert_eq!(as_found(&db.pool).await, ("Gulshan".into(), false, 0));
    db.shutdown().await;

    // ---- a newer program whose migrations go through ------------------------------------
    let mut db = Database::open_held_with(
        source(),
        &newer_program(&[(9001, CHANGES)]),
        folder.clone(),
        NEWER,
    )
    .await
    .expect("the newer program");
    assert_eq!(
        as_found(&db.pool).await,
        ("Renamed by the update".into(), true, 1),
        "migrated, and the copy is kept until the service is ready"
    );
    db.ready().await.expect("ready");
    assert_eq!(
        as_found(&db.pool).await,
        ("Renamed by the update".into(), true, 0)
    );
    let ended = journal::load(&folder).outcome.unwrap();
    assert_eq!(
        (ended.result, ended.running.as_str()),
        (EndedAs::Done, NEWER)
    );
    db.shutdown().await;
    assert_eq!(cluster_state(&dir), "shut down");
    let _ = std::fs::remove_dir_all(&dir);
}
