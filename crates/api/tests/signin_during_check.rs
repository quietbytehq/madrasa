//! Signing in while a backup is being checked (ADR 0014). Needs PostgreSQL via
//! `MADRASA_TEST_DATABASE_URL`.
//!
//! Alone in this file on purpose: it measures time, and tests of one file run side by side.
//!
//! What it holds: in a 24-hour long-run test (v0.6.1) five requests, signing in and out
//! among them, were not answered for two minutes. The server was checking a backup while
//! visitors of the test asked for "Export everything" and left; every one of those exports
//! was carried out to its end on the threads that answer requests, and for a while all of
//! those threads were building workbooks.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use madrasa_api::{router, AppState};
use madrasa_db::testing::TestDb;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

/// The longest a sign-in may take while the check runs.
const LIMIT: Duration = Duration::from_secs(2);

async fn send(
    app: Router,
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
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn sign_in(app: &Router) -> String {
    let body = json!({ "username": "ayesha", "password": "admin-password-1" });
    let (s, b) = send(app.clone(), Method::POST, "/auth/login", None, Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    b["token"].as_str().unwrap().into()
}

/// A server with two threads for its requests (a small school PC), as `madrasa-server`
/// runs: several threads, each of which a long computation would keep.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signing_in_stays_under_two_seconds_while_a_backup_is_checked() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.pool.clone()).await.unwrap();
    let app = router(state.clone());
    let dir = std::env::temp_dir().join(format!("madrasa-signin-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();

    let (s, b) = send(app.clone(), Method::POST, "/setup", None, Some(json!({ "school_name": "Gulshan", "school_code": "KHI-MC", "academic_year_start_month": 4, "admin_full_name": "Ayesha", "admin_username": "ayesha", "admin_password": "admin-password-1", "backup_password": "backup-password-1" }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let admin = sign_in(&app).await;
    let settings = json!({ "enabled": false, "time": "02:00", "directory": dir.display().to_string(), "keep": 3 });
    let (s, b) = send(
        app.clone(),
        Method::PUT,
        "/backup/settings",
        Some(&admin),
        Some(settings),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    // A school that has been in use for a while: an audit log long enough that the test
    // restore and the workbook are seconds of work, not a blink.
    sqlx::query(
        "INSERT INTO audit_log (id, school_id, actor_user_id, action, entity, entity_id, new_value, at, hlc)
         SELECT gen_random_uuid(), a.school_id, a.actor_user_id, 'login', 'session', gen_random_uuid(),
                jsonb_build_object('note', repeat('signed in at the office PC ', 6)),
                now() - (n || ' seconds')::interval, a.hlc
         FROM (SELECT school_id, actor_user_id, hlc FROM audit_log WHERE action = 'login' LIMIT 1) a,
              generate_series(1, 60000) n",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    // Signing in on a quiet server, for the record.
    let mut quiet = Duration::ZERO;
    for _ in 0..3 {
        let asked = Instant::now();
        sign_in(&app).await;
        quiet = quiet.max(asked.elapsed());
    }

    // "Back up now": answered when the file is written; the check follows by itself.
    let (s, run) = send(
        app.clone(),
        Method::POST,
        "/backup/run",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{run}");

    // Meanwhile, as in the long-run test: visitors ask for the whole school as a workbook
    // and leave after a moment, one after the other; and one export is waited for.
    let over = Arc::new(AtomicBool::new(false));
    let left = Arc::new(AtomicUsize::new(0));
    let leavers = {
        let (app, admin, over, left) = (app.clone(), admin.clone(), over.clone(), left.clone());
        tokio::spawn(async move {
            let mut n = 0u64;
            while !over.load(Ordering::SeqCst) {
                let stay = Duration::from_millis(20 + (n * 37) % 130);
                let asked = send(
                    app.clone(),
                    Method::GET,
                    "/export/everything",
                    Some(&admin),
                    None,
                );
                if tokio::time::timeout(stay, asked).await.is_err() {
                    left.fetch_add(1, Ordering::SeqCst);
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
                n += 1;
            }
        })
    };
    let waited_for = {
        let (app, admin) = (app.clone(), admin.clone());
        tokio::spawn(async move {
            send(app, Method::GET, "/export/everything", Some(&admin), None)
                .await
                .0
        })
    };

    // And people sign in, one after the other, until the check has its verdict.
    let started = Instant::now();
    let mut times: Vec<Duration> = Vec::new();
    let verdict = loop {
        let asked = Instant::now();
        let token = sign_in(&app).await;
        times.push(asked.elapsed());
        let (s, status) = send(
            app.clone(),
            Method::GET,
            "/backup/status",
            Some(&token),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{status}");
        if !status["check"].is_null() {
            break status;
        }
        assert!(
            started.elapsed() < Duration::from_secs(300),
            "the backup was never checked; sign-ins so far: {times:?}"
        );
    };
    over.store(true, Ordering::SeqCst);
    leavers.await.unwrap();
    assert_eq!(waited_for.await.unwrap(), StatusCode::OK);

    let slowest = times.iter().max().copied().unwrap();
    let report = format!(
        "{} sign-ins during a check of {:.1} s, slowest {:.2} s (quiet: {:.2} s); {} exports asked for and left",
        times.len(),
        started.elapsed().as_secs_f64(),
        slowest.as_secs_f64(),
        quiet.as_secs_f64(),
        left.load(Ordering::SeqCst),
    );
    println!("{report}");
    assert_eq!(verdict["check"], "verified", "{verdict}");
    assert!(
        times.len() >= 4 && left.load(Ordering::SeqCst) >= 2,
        "too little happened during the check for this test to mean anything: {report}"
    );
    assert!(
        slowest <= LIMIT,
        "signing in took over {LIMIT:?} while a backup was being checked: {report}; all: {times:?}"
    );

    state.background.close().await;
    std::fs::remove_dir_all(&dir).ok();
    db.cleanup().await;
}
