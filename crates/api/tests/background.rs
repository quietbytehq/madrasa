//! Long work and the people at the screens (ADR 0014): background work has its own database
//! connections, long jobs run one at a time, a check gives way, an export nobody waits for
//! any more stops. Need PostgreSQL via `MADRASA_TEST_DATABASE_URL`.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use madrasa_api::{background, router, AppState};
use madrasa_db::testing::TestDb;
use madrasa_db::Actor;
use serde_json::{json, Value};
use std::time::Duration;
use tower::ServiceExt;

/// One request to the app, as the desktop app or a client PC sends it. Returns the status
/// and the body (JSON where it is JSON).
async fn send(
    app: Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value, usize) {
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
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value, bytes.len())
}

/// The same request, sent from a task of its own (so that the test can go on meanwhile).
fn sending(
    app: &Router,
    method: Method,
    path: &'static str,
    token: &str,
    body: Option<Value>,
) -> tokio::task::JoinHandle<(StatusCode, Value, usize)> {
    let (app, token) = (app.clone(), token.to_string());
    tokio::spawn(async move { send(app, method, path, Some(&token), body).await })
}

struct App {
    db: Option<TestDb>,
    state: AppState,
    app: Router,
    dir: std::path::PathBuf,
}

impl App {
    async fn new() -> Option<App> {
        let db = TestDb::new().await?;
        let state = AppState::new(db.pool.clone()).await.unwrap();
        let app = router(state.clone());
        let dir =
            std::env::temp_dir().join(format!("madrasa-background-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Some(App {
            db: Some(db),
            state,
            app,
            dir,
        })
    }

    async fn get(&self, path: &str, token: &str) -> (StatusCode, Value) {
        let (s, v, _) = send(self.app.clone(), Method::GET, path, Some(token), None).await;
        (s, v)
    }

    async fn post(&self, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
        let (s, v, _) = send(
            self.app.clone(),
            Method::POST,
            path,
            Some(token),
            Some(body),
        )
        .await;
        (s, v)
    }

    async fn login(&self) -> String {
        let body = json!({ "username": "ayesha", "password": "admin-password-1" });
        let (s, b, _) = send(
            self.app.clone(),
            Method::POST,
            "/auth/login",
            None,
            Some(body),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        b["token"].as_str().unwrap().into()
    }

    /// A school, its administrator signed in, and backups going to a folder of this test.
    async fn seed(&self) -> (String, uuid::Uuid) {
        let (s, b, _) = send(self.app.clone(), Method::POST, "/setup", None, Some(json!({ "school_name": "Gulshan", "school_code": "KHI-MC", "academic_year_start_month": 4, "admin_full_name": "Ayesha", "admin_username": "ayesha", "admin_password": "admin-password-1", "backup_password": "backup-password-1" }))).await;
        assert_eq!(s, StatusCode::OK, "{b}");
        let school_id = b["school_id"].as_str().unwrap().parse().unwrap();
        let admin = self.login().await;
        let settings = json!({ "enabled": false, "time": "02:00", "directory": self.dir.display().to_string(), "keep": 5 });
        let (s, b, _) = send(
            self.app.clone(),
            Method::PUT,
            "/backup/settings",
            Some(&admin),
            Some(settings),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{b}");
        (admin, school_id)
    }

    /// The backup runs, oldest first, once every one of them has its check's verdict.
    async fn runs_when_all_checked(&self, admin: &str, expect: usize) -> Vec<Value> {
        for _ in 0..600 {
            let (_, runs) = self.get("/backup/runs?limit=50", admin).await;
            let mut runs = runs.as_array().cloned().unwrap_or_default();
            if runs.len() == expect && runs.iter().all(|r| !r["verify_status"].is_null()) {
                runs.sort_by_key(|r| r["finished_at"].as_str().map(str::to_owned));
                return runs;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the backups were never all checked");
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn finish(mut self) {
        // What is still at work in the background gives its connections back first.
        for _ in 0..100 {
            if !self.state.background.busy() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.state.background.close().await;
        std::fs::remove_dir_all(&self.dir).ok();
        if let Some(db) = self.db.take() {
            db.cleanup().await;
        }
    }
}

macro_rules! app {
    () => {
        match App::new().await {
            Some(a) => a,
            None => return,
        }
    };
}

/// The promise to the people at the screens. Every connection the requests have is taken
/// and kept; a whole nightly backup, with its test restore, still runs to its verdict. If
/// any step of it asked the requests' pool for a connection, it would wait for ever.
#[tokio::test]
async fn a_backup_and_its_check_take_no_connection_from_the_requests() {
    let app = app!();
    let (_admin, school_id) = app.seed().await;
    let all = app.state.pool.options().get_max_connections();
    let mut held = Vec::new();
    for _ in 0..all {
        held.push(app.state.pool.acquire().await.unwrap());
    }
    assert_eq!(app.state.pool.num_idle(), 0);

    let run = tokio::time::timeout(
        Duration::from_secs(120),
        madrasa_api::backup::run_backup(
            &app.state,
            Actor::system_for(school_id),
            school_id,
            "scheduled",
        ),
    )
    .await
    .expect("the backup waited for a connection of the requests' pool")
    .unwrap();
    assert_eq!(
        (run.status.as_str(), run.verify_status.as_deref()),
        ("ok", Some("verified")),
        "{:?}",
        run.verify_message
    );
    assert_eq!(held.len() as u32, all);
    drop(held);
    app.finish().await;
}

/// And the other way round: with every background connection taken and a long job holding
/// the turn, signing in, a screen and signing out are answered as on a quiet day.
#[tokio::test]
async fn requests_do_not_wait_for_background_work() {
    let app = app!();
    let (admin, _) = app.seed().await;
    let turn = app.state.background.turn().await;
    let mut held = Vec::new();
    for _ in 0..background::CONNECTIONS {
        held.push(app.state.background.pool.acquire().await.unwrap());
    }
    let quick = async {
        let token = app.login().await;
        let (s, _) = app.get("/students", &token).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _) = app.get("/backup/status", &admin).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _) = app.post("/auth/logout", &token, json!({})).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    };
    tokio::time::timeout(Duration::from_secs(10), quick)
        .await
        .expect("a request waited for background work");
    drop(held);
    drop(turn);
    app.finish().await;
}

/// "Back up now" and "Export everything" are long jobs: while one has the turn the others
/// wait, and nothing of theirs has begun. Then each runs, one after the other.
#[tokio::test]
async fn a_backup_and_an_export_wait_for_their_turn() {
    let app = app!();
    let (admin, _) = app.seed().await;
    let turn = app.state.background.turn().await;
    let backup = sending(
        &app.app,
        Method::POST,
        "/backup/run",
        &admin,
        Some(json!({})),
    );
    let export = sending(&app.app, Method::GET, "/export/everything", &admin, None);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(
        !backup.is_finished() && !export.is_finished(),
        "a long job did not wait for its turn"
    );
    assert_eq!(
        app.count("SELECT count(*) FROM backup_runs").await,
        0,
        "the backup began without the turn"
    );
    assert_eq!(
        app.count("SELECT count(*) FROM audit_log WHERE action = 'report' AND entity = 'export'")
            .await,
        0
    );
    drop(turn);
    let (s, run, _) = backup.await.unwrap();
    assert_eq!(s, StatusCode::OK, "{run}");
    let (s, _, size) = export.await.unwrap();
    assert_eq!(s, StatusCode::OK);
    assert!(size > 5_000, "the workbook is {size} bytes");
    let runs = app.runs_when_all_checked(&admin, 1).await;
    assert_eq!(runs[0]["verify_status"], "verified", "{}", runs[0]);
    app.finish().await;
}

/// The check of a backup is the least urgent of the long jobs. While another job holds the
/// turn it does not finish (it does nothing), and it finishes once the turn is free.
#[tokio::test]
async fn a_check_does_nothing_while_another_long_job_has_the_turn() {
    let app = app!();
    let (admin, _) = app.seed().await;
    let (s, run) = app.post("/backup/run", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{run}");
    // Asking for the turn is what a backup or an export does: the check gives way at its
    // next pause, wherever it is.
    let turn = tokio::time::timeout(Duration::from_secs(60), app.state.background.turn())
        .await
        .expect("the check never gave way");
    let (_, status) = app.get("/backup/status", &admin).await;
    if status["check"].is_null() {
        // Caught in the middle (the usual case): held up for as long as the turn is kept.
        // What the check's own connection last did, and when: it must not move on.
        let doing = "SELECT COALESCE(max(query_start::text || ' ' || state_change::text || ' ' || query), 'not connected')
                     FROM pg_stat_activity
                     WHERE datname = current_database() AND application_name = 'madrasa backup check'";
        let before: String = sqlx::query_scalar(doing)
            .fetch_one(&app.state.pool)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (_, status) = app.get("/backup/status", &admin).await;
        assert!(
            status["check"].is_null(),
            "the check finished beside another long job: {status}"
        );
        let after: String = sqlx::query_scalar(doing)
            .fetch_one(&app.state.pool)
            .await
            .unwrap();
        assert_eq!(
            before, after,
            "the test restore went on beside another long job"
        );
    }
    drop(turn);
    let runs = app.runs_when_all_checked(&admin, 1).await;
    assert_eq!(runs[0]["verify_status"], "verified", "{}", runs[0]);
    // A connection that has just been closed is gone from PostgreSQL's list a moment later.
    let mut open = 1;
    for _ in 0..100 {
        open = app.count("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND application_name = 'madrasa backup check'").await;
        if open == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(open, 0, "the check's connection was left open");
    app.finish().await;
}

/// Three backups in a row, faster than a check takes. The newest is checked by a test
/// restore; one that was overtaken before its check's turn came is not restored for nothing
/// (and says so); and none is reported as failed.
#[tokio::test]
async fn a_backup_overtaken_before_its_check_is_skipped_and_the_newest_is_checked() {
    let app = app!();
    let (admin, _) = app.seed().await;
    let (s, first) = app.post("/backup/run", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{first}");
    let second = sending(
        &app.app,
        Method::POST,
        "/backup/run",
        &admin,
        Some(json!({})),
    );
    let third = sending(
        &app.app,
        Method::POST,
        "/backup/run",
        &admin,
        Some(json!({})),
    );
    for made in [second, third] {
        let (s, run, _) = made.await.unwrap();
        assert_eq!(s, StatusCode::OK, "{run}");
    }
    let runs = app.runs_when_all_checked(&admin, 3).await;
    let verdicts: Vec<&str> = runs
        .iter()
        .map(|r| r["verify_status"].as_str().unwrap())
        .collect();
    assert_eq!(verdicts[2], "verified", "the newest backup: {verdicts:?}");
    assert_eq!(
        verdicts[1], "skipped",
        "the one in the middle: {verdicts:?}"
    );
    assert!(
        runs[1]["verify_message"]
            .as_str()
            .unwrap()
            .starts_with("A newer backup was made"),
        "{}",
        runs[1]
    );
    assert_ne!(verdicts[0], "failed", "{}", runs[0]);
    // What people see is the newest backup's verdict.
    let (_, status) = app.get("/backup/status", &admin).await;
    assert_eq!(status["check"], "verified", "{status}");
    assert!(status["last_error"].is_null());
    app.finish().await;
}

/// The long-run test's visitor who "closes the window" a few milliseconds after asking for
/// the whole school as a workbook. Until v0.6.1 every such export was carried out to its
/// end for nobody, several at a time, on the threads that answer requests. Now it stops:
/// nothing is written to the audit log for it, and the turn is free again at once.
#[tokio::test]
async fn an_export_nobody_waits_for_any_more_stops() {
    let app = app!();
    let (admin, _) = app.seed().await;
    let mut abandoned = 0i64;
    let mut completed = 0i64;
    for i in 0..30u64 {
        let cut = Duration::from_micros(400 * i);
        let asked = send(
            app.app.clone(),
            Method::GET,
            "/export/everything",
            Some(&admin),
            None,
        );
        match tokio::time::timeout(cut, asked).await {
            Err(_) => abandoned += 1,
            Ok((s, _, _)) => {
                assert_eq!(s, StatusCode::OK);
                completed += 1;
            }
        }
    }
    assert!(abandoned >= 10, "only {abandoned} exports were cut short");
    // Free again within moments, not after thirty exports' worth of work.
    let waited = std::time::Instant::now();
    while app.state.background.busy() {
        assert!(
            waited.elapsed() < Duration::from_secs(3),
            "an abandoned export is still running"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        app.count("SELECT count(*) FROM audit_log WHERE action = 'report' AND entity = 'export'")
            .await,
        completed,
        "an export that was left ({abandoned} were) was carried out all the same"
    );
    // And one that is waited for still arrives.
    let (s, _, size) = send(
        app.app.clone(),
        Method::GET,
        "/export/everything",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(size > 5_000);
    app.finish().await;
}
