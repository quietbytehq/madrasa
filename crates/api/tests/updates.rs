//! In-app updates, the safety net (ADR 0015 §3): who may update, the backup that must be
//! made and checked first, and a start that puts the records back when the new program
//! cannot bring them to its version. Needs PostgreSQL via `MADRASA_TEST_DATABASE_URL`.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use madrasa_api::bootstrap::{Database, DatabaseSource, NotUpdated};
use madrasa_api::updates::journal::{self, EndedAs, How, Stage};
use madrasa_api::{router, AppState, VERSION};
use madrasa_core::password::hash_password;
use madrasa_core::permissions::RoleCode;
use madrasa_core::update::Version;
use madrasa_db::testing::TestDb;
use madrasa_db::{roles, users, Actor, MIGRATOR};
use serde_json::{json, Value};
use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::{Connection, SqlSafeStr};
use std::path::PathBuf;
use tower::ServiceExt;

struct App {
    db: Option<TestDb>,
    state: AppState,
    app: Router,
    /// The update journal's folder, this test's own.
    folder: PathBuf,
}

impl App {
    async fn new() -> Option<App> {
        let db = TestDb::new().await?;
        let folder = temp_dir("journal");
        let state = AppState::new(db.pool.clone())
            .await
            .unwrap()
            .with_updates_folder(&folder);
        let app = router(state.clone());
        Some(App {
            db: Some(db),
            state,
            app,
            folder,
        })
    }
    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"));
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    }
    async fn get(&self, p: &str, t: &str) -> (StatusCode, Value) {
        self.call(Method::GET, p, Some(t), None).await
    }
    async fn post(&self, p: &str, t: &str, b: Value) -> (StatusCode, Value) {
        self.call(Method::POST, p, Some(t), Some(b)).await
    }
    async fn put(&self, p: &str, t: &str, b: Value) -> (StatusCode, Value) {
        self.call(Method::PUT, p, Some(t), Some(b)).await
    }
    async fn login(&self, u: &str, p: &str) -> String {
        let (s, b) = self
            .call(
                Method::POST,
                "/auth/login",
                None,
                Some(json!({ "username": u, "password": p })),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        b["token"].as_str().unwrap().into()
    }
    async fn user_with_role(&self, school_id: &str, username: &str, role: RoleCode) -> String {
        let sid: uuid::Uuid = school_id.parse().unwrap();
        let mut c = self.state.pool.acquire().await.unwrap();
        let u = users::create(
            &mut c,
            &self.state.hlc,
            Actor::system_for(sid),
            users::NewUser {
                school_id: sid,
                username: username.into(),
                full_name: username.into(),
                email: None,
                password_hash: hash_password("user-password-1").unwrap(),
            },
        )
        .await
        .unwrap();
        let r = roles::find_by_code(&mut c, sid, role.code()).await.unwrap();
        roles::assign(&mut c, &self.state.hlc, Actor::system_for(sid), u.id, &r)
            .await
            .unwrap();
        drop(c);
        self.login(username, "user-password-1").await
    }
    /// A school with its principal signed in, and backups going to a folder of the test's.
    async fn school(&self) -> (String, String, PathBuf) {
        let (s, b) = self
            .call(
                Method::POST,
                "/setup",
                None,
                Some(json!({
                    "school_name": "Gulshan", "school_code": "KHI-MC",
                    "academic_year_start_month": 4, "admin_full_name": "Ayesha",
                    "admin_username": "ayesha", "admin_password": "admin-password-1",
                    "backup_password": "backup-password-1"
                })),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        let school_id = b["school_id"].as_str().unwrap().to_string();
        let principal = self.login("ayesha", "admin-password-1").await;
        let backups = temp_dir("backups");
        let (s, b) = self
            .put(
                "/backup/settings",
                &principal,
                json!({ "enabled": false, "time": "02:00", "directory": backups.display().to_string(), "keep": 5 }),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        (principal, school_id, backups)
    }
    /// What the audit log holds about updates of the program, oldest first.
    async fn audited(&self) -> Vec<(Option<uuid::Uuid>, Value, Value)> {
        audited(&self.state.pool).await
    }
    async fn finish(mut self) {
        self.state.background.close().await;
        if let Some(db) = self.db.take() {
            db.cleanup().await;
        }
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

async fn audited(pool: &sqlx::PgPool) -> Vec<(Option<uuid::Uuid>, Value, Value)> {
    sqlx::query_as(
        "SELECT actor_user_id, COALESCE(old_value, 'null'::jsonb), new_value FROM audit_log
          WHERE action = 'program_update' AND entity = 'program' ORDER BY at, id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

macro_rules! app {
    () => {
        match App::new().await {
            Some(a) => a,
            None => return,
        }
    };
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "madrasa-update-test-{name}-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A version newer than the one under test.
fn next_version() -> String {
    let v = Version::parse(VERSION).unwrap();
    format!("{}.{}.{}", v.major, v.minor, v.patch + 1)
}

#[tokio::test]
async fn only_the_principal_and_administrators_may_update_or_change_the_setting() {
    let app = app!();
    let (principal, school_id, backups) = app.school().await;
    let admin = app
        .user_with_role(&school_id, "admin1", RoleCode::Admin)
        .await;
    let accountant = app
        .user_with_role(&school_id, "acc1", RoleCode::Accountant)
        .await;
    let teacher = app
        .user_with_role(&school_id, "teach1", RoleCode::Teacher)
        .await;

    for (who, token) in [("principal", &principal), ("admin", &admin)] {
        let (s, permit) = app.get("/updates/permit", token).await;
        assert_eq!(s, StatusCode::OK, "{who}: {permit}");
        assert_eq!(permit["may_install"], true);
        assert_eq!(permit["version"], VERSION);
        assert_eq!(permit["daily_check"], true, "on until someone turns it off");
        assert_eq!(permit["backup_ready"], true);
        let (s, _) = app.get("/updates/settings", token).await;
        assert_eq!(s, StatusCode::OK, "{who}");
    }
    for (who, token) in [("accountant", &accountant), ("teacher", &teacher)] {
        for (method, path, body) in [
            (Method::GET, "/updates/permit", None),
            (Method::GET, "/updates/settings", None),
            (
                Method::PUT,
                "/updates/settings",
                Some(json!({ "daily_check": false })),
            ),
            (
                Method::POST,
                "/updates/prepare",
                Some(json!({ "to": next_version(), "how": "in_app" })),
            ),
        ] {
            let (s, b) = app.call(method.clone(), path, Some(token), body).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{who} {method} {path}: {b}");
        }
    }
    // Nobody at all without signing in.
    let (s, _) = app
        .call(
            Method::POST,
            "/updates/prepare",
            None,
            Some(json!({ "to": next_version(), "how": "in_app" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // A refused person started nothing: no backup, no journal.
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM backup_runs")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
    assert_eq!(journal::load(&app.folder), journal::Journal::default());

    // The daily look can be turned off, by those who may, and the change is audited.
    let (s, b) = app
        .put("/updates/settings", &admin, json!({ "daily_check": false }))
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, settings) = app.get("/updates/settings", &principal).await;
    assert_eq!(settings["daily_check"], false);
    let (_, permit) = app.get("/updates/permit", &principal).await;
    assert_eq!(permit["daily_check"], false);
    let changes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE entity = 'setting' AND new_value->>'key' = 'updates.daily_check'",
    )
    .fetch_one(&app.state.pool)
    .await
    .unwrap();
    assert_eq!(changes, 1, "the change of the setting is in the audit log");
    std::fs::remove_dir_all(&backups).ok();
    app.finish().await;
}

#[tokio::test]
async fn an_update_is_prepared_by_a_backup_that_is_made_and_checked_first() {
    let app = app!();
    let (principal, school_id, backups) = app.school().await;
    let to = next_version();

    let (s, prepared) = app
        .post(
            "/updates/prepare",
            &principal,
            json!({ "to": to, "how": "in_app" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{prepared}");
    assert_eq!(prepared["from"], VERSION);
    assert_eq!(prepared["to"], to);
    // The answer comes with the check already made: nothing is left running behind it.
    assert_eq!(prepared["backup"]["trigger"], "pre_update");
    assert_eq!(prepared["backup"]["status"], "ok");
    assert_eq!(
        prepared["backup"]["verify_status"], "verified",
        "{prepared}"
    );
    let file = prepared["backup"]["file_path"].as_str().unwrap();
    assert!(std::path::Path::new(file).starts_with(&backups), "{file}");
    assert!(std::fs::metadata(file).unwrap().len() > 0);

    // The journal knows who, what, and which backup.
    let j = journal::load(&app.folder);
    let attempt = j.attempt.expect("an attempt under way");
    assert_eq!(
        attempt.id.to_string(),
        prepared["attempt"].as_str().unwrap()
    );
    assert_eq!(attempt.stage, Stage::Prepared);
    assert_eq!(attempt.how, How::InApp);
    assert_eq!(attempt.from, VERSION);
    assert_eq!(attempt.to.as_deref(), Some(to.as_str()));
    assert_eq!(attempt.by.as_ref().unwrap().name, "Ayesha");
    assert_eq!(attempt.school_id.unwrap().to_string(), school_id);
    assert_eq!(attempt.backup.as_ref().unwrap().file, file);
    assert_eq!(j.outcome, None);

    // And so does the audit log.
    let audited = app.audited().await;
    assert_eq!(audited.len(), 1, "{audited:?}");
    let (by, old, new) = &audited[0];
    assert_eq!(*by, Some(attempt.by.unwrap().user_id));
    assert_eq!(old["version"], VERSION);
    assert_eq!(new["version"], to);
    assert_eq!(new["result"], "started");
    assert_eq!(new["backup_file"], file);

    // What is not an update is refused before any backup is made.
    for (body, status) in [
        (
            json!({ "to": VERSION, "how": "in_app" }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "to": "0.0.1", "how": "file" }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "to": "the newest", "how": "in_app" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "to": to, "how": "by_hand" }),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let (s, b) = app.post("/updates/prepare", &principal, body.clone()).await;
        assert_eq!(s, status, "{body}: {b}");
    }
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM backup_runs")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(runs, 1, "only the one update made a backup");
    std::fs::remove_dir_all(&backups).ok();
    app.finish().await;
}

#[tokio::test]
async fn without_a_good_backup_the_update_does_not_start() {
    let app = app!();
    let (principal, _school_id, backups) = app.school().await;
    // The backup folder is gone (a USB drive that was pulled): a file stands where it was.
    std::fs::remove_dir_all(&backups).unwrap();
    std::fs::write(&backups, b"not a folder").unwrap();

    let (s, refused) = app
        .post(
            "/updates/prepare",
            &principal,
            json!({ "to": next_version(), "how": "file" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{refused}");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("The backup could not be made"),
        "{message}"
    );
    assert!(
        message.ends_with("Madrasa was not updated and nothing was changed."),
        "{message}"
    );

    // Nothing is left under way; the journal and the audit log say why it stopped.
    let j = journal::load(&app.folder);
    assert_eq!(j.attempt, None);
    let ended = j.outcome.expect("an outcome");
    assert_eq!(ended.result, EndedAs::BackupRefused);
    assert_eq!(ended.attempt.how, How::File);
    assert!(ended.recorded, "written to the audit log at once");
    let audited = app.audited().await;
    assert_eq!(audited.len(), 1, "{audited:?}");
    assert_eq!(audited[0].2["result"], "backup_refused");
    assert_eq!(audited[0].2["records_as_before"], true);
    assert!(audited[0].2["reason"]
        .as_str()
        .unwrap()
        .contains("The backup could not be made"));
    std::fs::remove_file(&backups).ok();
    app.finish().await;
}

/// An external database whose account may not create another: the copy that makes a
/// failed update undoable could not be made, so the update is refused before anything
/// (no backup run, no attempt in the journal, nothing in the audit log).
#[tokio::test]
async fn where_no_copy_of_the_records_can_be_made_the_update_is_not_begun() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let role = format!("madrasa_plain_{}", uuid::Uuid::new_v4().simple());
    for statement in [
        format!("CREATE ROLE \"{role}\" LOGIN PASSWORD 'only-for-this-test' NOCREATEDB"),
        format!("GRANT ALL ON SCHEMA public TO \"{role}\""),
        format!("GRANT ALL ON ALL TABLES IN SCHEMA public TO \"{role}\""),
        format!("GRANT ALL ON ALL SEQUENCES IN SCHEMA public TO \"{role}\""),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&db.pool)
            .await
            .unwrap();
    }
    let scheme_end = db.url.find("://").unwrap() + 3;
    let rest = &db.url[scheme_end..];
    let host_and_database = rest.rsplit_once('@').map(|(_, r)| r).unwrap_or(rest);
    let url = format!(
        "{}{role}:only-for-this-test@{host_and_database}",
        &db.url[..scheme_end]
    );
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let folder = temp_dir("journal");
    let state = AppState::new(pool.clone())
        .await
        .unwrap()
        .with_updates_folder(&folder);
    let app = App {
        db: None,
        app: router(state.clone()),
        state,
        folder,
    };
    let (principal, _school_id, backups) = app.school().await;

    let (s, permit) = app.get("/updates/permit", &principal).await;
    assert_eq!(s, StatusCode::OK, "{permit}");
    assert_eq!(permit["may_install"], true);
    let (s, refused) = app
        .post(
            "/updates/prepare",
            &principal,
            json!({ "to": next_version(), "how": "in_app" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{refused}");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(message.contains("may not create a database"), "{message}");
    assert!(
        message.ends_with("Madrasa was not updated and nothing was changed."),
        "{message}"
    );
    let j = journal::load(&app.folder);
    assert_eq!((j.attempt, j.outcome.is_none()), (None, true));
    assert!(app.audited().await.is_empty());
    let (s, runs) = app.get("/backup/runs", &principal).await;
    assert_eq!(s, StatusCode::OK, "{runs}");
    assert_eq!(runs.as_array().map(Vec::len), Some(0), "{runs}");
    assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 0);

    std::fs::remove_dir_all(&backups).ok();
    app.state.background.close().await;
    std::fs::remove_dir_all(&app.folder).ok();
    pool.close().await;
    let dropped = format!("DROP OWNED BY \"{role}\"");
    sqlx::query(sqlx::AssertSqlSafe(dropped))
        .execute(&db.pool)
        .await
        .unwrap();
    let dropped = format!("DROP ROLE \"{role}\"");
    sqlx::query(sqlx::AssertSqlSafe(dropped))
        .execute(&db.pool)
        .await
        .unwrap();
    db.cleanup().await;
}

// ---- the start that follows an update ---------------------------------------------------

/// The program's own migrations, and after them what a newer program would bring.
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

const CHANGES: &str = "
    CREATE TABLE update_test_things (id UUID PRIMARY KEY, name TEXT NOT NULL);
    ALTER TABLE schools ADD COLUMN update_test_note TEXT NOT NULL DEFAULT 'changed';
    UPDATE schools SET name = 'Renamed by the update';
    DELETE FROM sessions;
";
const FAILS: &str = "SELECT 1 / 0;";

/// The school's name, how many people can sign in, and which migrations are on record:
/// enough to tell the records of before from the records of a half-made update.
async fn records(url: &str) -> (String, i64, i64, i64) {
    let mut c = sqlx::PgConnection::connect(url).await.unwrap();
    let name: String = sqlx::query_scalar("SELECT name FROM schools")
        .fetch_one(&mut c)
        .await
        .unwrap();
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut c)
        .await
        .unwrap();
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&mut c)
        .await
        .unwrap();
    let last: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&mut c)
        .await
        .unwrap();
    c.close().await.ok();
    (name, users, sessions, last)
}

async fn copy_exists(pool_url: &str) -> bool {
    let place = madrasa_db::guard::Place::parse(pool_url).unwrap();
    madrasa_db::guard::cut_short(&place).await.unwrap()
}

/// A school that asked for an update: backup made and checked, attempt in the journal,
/// the old program stopped. Returns the database's URL, the journal's folder and the
/// database (to remove at the end).
async fn a_school_about_to_update() -> Option<(String, PathBuf, PathBuf, TestDb)> {
    let mut app = App::new().await?;
    let (principal, _school_id, backups) = app.school().await;
    let (s, b) = app
        .post(
            "/updates/prepare",
            &principal,
            json!({ "to": next_version(), "how": "in_app" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    // The shell hands the package to the installer and the old program stops.
    journal::update(&app.folder, |j| j.installing(None));
    app.state.background.close().await;
    let db = app.db.take().unwrap();
    db.pool.close().await;
    Some((db.url.clone(), app.folder.clone(), backups, db))
}

#[tokio::test]
async fn a_failed_migration_puts_the_records_back_and_says_so_plainly() {
    let Some((url, folder, backups, db)) = a_school_about_to_update().await else {
        return;
    };
    let before = records(&url).await;
    assert_eq!(before.0, "Gulshan");

    // The new program: its first migration goes through, its second fails.
    let newer = newer_program(&[(9001, CHANGES), (9002, FAILS)]);
    let failed = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .err()
    .expect("the new program must not come up");
    let not_updated = failed
        .downcast_ref::<NotUpdated>()
        .expect("the start says it as an update that did not happen");
    let message = not_updated.to_string();
    assert!(
        message.contains(&format!(
            "The update to version {} did not happen",
            next_version()
        )),
        "{message}"
    );
    assert!(message.contains("division by zero"), "{message}");
    assert!(
        message.contains("put back exactly as they were before the update"),
        "{message}"
    );

    assert_eq!(records(&url).await, before, "the records are as they were");
    assert!(!copy_exists(&url).await);
    let j = journal::load(&folder);
    assert_eq!(j.attempt, None);
    let ended = j.outcome.clone().unwrap();
    assert_eq!(ended.result, EndedAs::PutBack);
    assert!(!ended.recorded, "no database was up to write the audit log");
    assert_eq!(ended.attempt.by.as_ref().unwrap().name, "Ayesha");

    // The previous program starts on them as if nothing had happened, and writes down
    // what was tried and how it ended.
    let mut old = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &MIGRATOR,
        folder.clone(),
        VERSION,
    )
    .await
    .expect("the previous program");
    old.ready().await.unwrap();
    let state = AppState::new(old.pool.clone()).await.unwrap();
    madrasa_api::updates::record_outcome(&state, &folder).await;
    let log = audited(&old.pool).await;
    assert_eq!(log.len(), 2, "asked for, and how it ended: {log:?}");
    assert_eq!(log[0].2["result"], "started");
    let (by, old_value, new_value) = &log[1];
    assert_eq!(*by, Some(ended.attempt.by.as_ref().unwrap().user_id));
    assert_eq!(old_value["version"], VERSION);
    assert_eq!(new_value["version"], next_version());
    assert_eq!(new_value["running"], next_version());
    assert_eq!(new_value["result"], "put_back");
    assert_eq!(new_value["records_as_before"], true);
    assert_eq!(new_value["asked_by"], "Ayesha");
    assert!(new_value["reason"]
        .as_str()
        .unwrap()
        .contains("division by zero"));
    assert!(journal::load(&folder).outcome.unwrap().recorded);
    // Once.
    madrasa_api::updates::record_outcome(&state, &folder).await;
    assert_eq!(audited(&old.pool).await.len(), 2);

    state.background.close().await;
    old.shutdown().await;
    std::fs::remove_dir_all(&backups).ok();
    std::fs::remove_dir_all(&folder).ok();
    db.cleanup().await;
}

#[tokio::test]
async fn a_good_update_keeps_its_way_back_until_the_service_is_ready() {
    let Some((url, folder, backups, db)) = a_school_about_to_update().await else {
        return;
    };
    let newer = newer_program(&[(9001, CHANGES)]);
    let mut new = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .expect("the new program");
    // Migrated, not yet serving: the copy is still there and the journal says how far.
    assert!(copy_exists(&url).await);
    assert_eq!(
        journal::load(&folder).attempt.unwrap().stage,
        Stage::Migrated
    );
    new.ready().await.expect("ready");
    assert!(!copy_exists(&url).await);
    let j = journal::load(&folder);
    assert_eq!(j.attempt, None);
    assert_eq!(j.outcome.as_ref().unwrap().result, EndedAs::Done);

    let state = AppState::new(new.pool.clone()).await.unwrap();
    madrasa_api::updates::record_outcome(&state, &folder).await;
    let log = audited(&new.pool).await;
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[1].2["result"], "done");
    assert_eq!(log[1].2["records_as_before"], false);
    assert_eq!(records(&url).await.0, "Renamed by the update");
    state.background.close().await;
    new.shutdown().await;

    // The next start has nothing to do, nothing to put back and nothing more to say.
    let mut again = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .unwrap();
    again.ready().await.unwrap();
    assert_eq!(journal::load(&folder), j_recorded(j));
    assert_eq!(records(&url).await.0, "Renamed by the update");
    again.shutdown().await;
    std::fs::remove_dir_all(&backups).ok();
    std::fs::remove_dir_all(&folder).ok();
    db.cleanup().await;
}

fn j_recorded(mut j: journal::Journal) -> journal::Journal {
    j.recorded();
    j
}

#[tokio::test]
async fn a_service_that_does_not_come_up_gives_the_records_back() {
    let Some((url, folder, backups, db)) = a_school_about_to_update().await else {
        return;
    };
    let before = records(&url).await;
    let newer = newer_program(&[(9001, CHANGES)]);
    let new = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .expect("the migrations run");
    assert_ne!(records(&url).await, before);
    // Then the service cannot be brought up.
    new.give_up("the address is already in use").await;
    assert_eq!(records(&url).await, before);
    assert!(!copy_exists(&url).await);
    let ended = journal::load(&folder).outcome.unwrap();
    assert_eq!(ended.result, EndedAs::PutBack);
    assert!(ended.message().contains("the address is already in use"));
    std::fs::remove_dir_all(&backups).ok();
    std::fs::remove_dir_all(&folder).ok();
    db.cleanup().await;
}

#[tokio::test]
async fn a_start_cut_short_is_undone_and_said_at_the_next_start() {
    let Some((url, folder, backups, db)) = a_school_about_to_update().await else {
        return;
    };
    let before = records(&url).await;
    let newer = newer_program(&[(9001, CHANGES)]);
    // The new program migrates, and the power goes before it serves.
    let new = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .unwrap();
    new.pool.close().await;
    std::mem::forget(new);
    assert_ne!(records(&url).await, before);

    // Power back, the new program again: the records go back and it says so.
    let failed = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer,
        folder.clone(),
        &next_version(),
    )
    .await
    .err()
    .expect("one start, one outcome");
    let message = failed.downcast_ref::<NotUpdated>().unwrap().to_string();
    assert!(message.contains("stopped in the middle"), "{message}");
    assert!(
        message.contains("put back exactly as they were before the update"),
        "{message}"
    );
    assert_eq!(records(&url).await, before);
    let ended = journal::load(&folder).outcome.unwrap();
    assert_eq!(ended.result, EndedAs::CutShort);
    assert_eq!(ended.attempt.by.unwrap().name, "Ayesha");
    std::fs::remove_dir_all(&backups).ok();
    std::fs::remove_dir_all(&folder).ok();
    db.cleanup().await;
}

/// An installer run by hand: nobody asked through the app, there is no journal, and the
/// guard works all the same.
#[tokio::test]
async fn a_program_installed_by_hand_is_guarded_too() {
    let mut app = app!();
    let (_principal, _school_id, backups) = app.school().await;
    app.state.background.close().await;
    let db = app.db.take().unwrap();
    db.pool.close().await;
    let (url, folder) = (db.url.clone(), app.folder.clone());
    let before = records(&url).await;
    assert_eq!(journal::load(&folder), journal::Journal::default());

    let failed = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &newer_program(&[(9001, CHANGES), (9002, FAILS)]),
        folder.clone(),
        &next_version(),
    )
    .await
    .err()
    .expect("must not come up");
    assert!(failed.downcast_ref::<NotUpdated>().is_some());
    assert_eq!(records(&url).await, before);
    let ended = journal::load(&folder).outcome.unwrap();
    assert_eq!(
        (ended.result, ended.attempt.how, ended.attempt.by),
        (EndedAs::PutBack, How::ByHand, None)
    );

    // An ordinary start writes nothing to the journal.
    let stamp = std::fs::metadata(folder.join(journal::FILE))
        .unwrap()
        .modified()
        .unwrap();
    let mut old = Database::open_held_with(
        DatabaseSource::External { url: url.clone() },
        &MIGRATOR,
        folder.clone(),
        VERSION,
    )
    .await
    .unwrap();
    old.ready().await.unwrap();
    assert_eq!(
        std::fs::metadata(folder.join(journal::FILE))
            .unwrap()
            .modified()
            .unwrap(),
        stamp
    );
    // The outcome is recorded against the school, by nobody in particular.
    let state = AppState::new(old.pool.clone()).await.unwrap();
    madrasa_api::updates::record_outcome(&state, &folder).await;
    let log = audited(&old.pool).await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].0, None);
    assert_eq!(
        log[0].1,
        Value::Null,
        "which version it replaced is not known"
    );
    assert_eq!(log[0].2["how"], "by_hand");
    assert_eq!(log[0].2["result"], "put_back");
    state.background.close().await;
    old.shutdown().await;
    std::fs::remove_dir_all(&backups).ok();
    std::fs::remove_dir_all(&folder).ok();
    db.cleanup().await;
}

// ---- what the desktop shell asks without a session -------------------------------------

#[tokio::test]
async fn anyone_may_ask_whether_the_school_looks_for_updates_and_nothing_more() {
    let app = app!();
    // Before there is a school: the default.
    let (s, policy) = app.call(Method::GET, "/updates/policy", None, None).await;
    assert_eq!(s, StatusCode::OK, "{policy}");
    assert_eq!(policy, json!({ "daily_check": true }));

    let (principal, _school_id, backups) = app.school().await;
    let (s, _) = app
        .put(
            "/updates/settings",
            &principal,
            json!({ "daily_check": false }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, policy) = app.call(Method::GET, "/updates/policy", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        policy,
        json!({ "daily_check": false }),
        "the answer, and nothing else"
    );
    // The permit says who is asking, for the journal.
    let (_, permit) = app.get("/updates/permit", &principal).await;
    assert_eq!(permit["who"]["name"], "Ayesha");
    assert!(permit["who"]["user_id"].as_str().unwrap().len() >= 32);
    std::fs::remove_dir_all(&backups).ok();
    app.finish().await;
}

/// "Tonight": the person chose in the afternoon and went home. At eleven nobody is signed
/// in, and the backup is asked for in their name. It is given only if they could still
/// ask for it themselves.
#[tokio::test]
async fn an_update_planned_for_the_night_is_prepared_only_if_its_chooser_still_may() {
    use madrasa_api::updates::{prepare_planned, Prepare};
    let app = app!();
    let (principal, school_id, backups) = app.school().await;
    let _admin = app
        .user_with_role(&school_id, "admin1", RoleCode::Admin)
        .await;
    let _teacher = app
        .user_with_role(&school_id, "teach1", RoleCode::Teacher)
        .await;
    let id_of = |username: &'static str| {
        let pool = app.state.pool.clone();
        async move {
            sqlx::query_scalar::<_, uuid::Uuid>("SELECT id FROM users WHERE username = $1")
                .bind(username)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let ask = || Prepare {
        to: next_version(),
        how: How::InApp,
    };
    let runs = || {
        let pool = app.state.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM backup_runs")
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    // Someone who never could.
    let refused = prepare_planned(&app.state, id_of("teach1").await, ask())
        .await
        .unwrap_err();
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    // Someone nobody knows.
    let refused = prepare_planned(&app.state, uuid::Uuid::now_v7(), ask())
        .await
        .unwrap_err();
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(runs().await, 0, "a refusal makes no backup");
    assert_eq!(journal::load(&app.folder), journal::Journal::default());

    // The administrator who chose "Tonight", still an administrator at eleven.
    let admin_id = id_of("admin1").await;
    let prepared = prepare_planned(&app.state, admin_id, ask())
        .await
        .expect("prepared in the administrator's name");
    assert_eq!(prepared.backup.verify_status.as_deref(), Some("verified"));
    let attempt = journal::load(&app.folder).attempt.unwrap();
    assert_eq!(attempt.by.as_ref().unwrap().name, "admin1");
    assert_eq!(attempt.stage, Stage::Prepared);
    let log = app.audited().await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].0, Some(admin_id), "audited as theirs");

    // The same administrator, whose account was closed in the evening.
    let (s, b) = app
        .call(
            Method::PATCH,
            &format!("/users/{admin_id}"),
            Some(&principal),
            Some(json!({ "is_active": false })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let refused = prepare_planned(&app.state, admin_id, ask())
        .await
        .unwrap_err();
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(
        refused.message.contains("can no longer install updates"),
        "{}",
        refused.message
    );
    assert_eq!(runs().await, 1, "no second backup");
    std::fs::remove_dir_all(&backups).ok();
    app.finish().await;
}
