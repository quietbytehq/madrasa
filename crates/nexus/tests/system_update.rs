//! The hub tells its administrators when a newer hub is published, and changes nothing
//! itself (ADR 0015 §7). The list of releases here is the test's own, on this machine.

mod common;

use axum::http::{Method, StatusCode};
use axum::routing::get;
use common::{config, Hub, ADMIN_PASSWORD, SETUP_TOKEN};
use madrasa_db::testing::TestDb;
use madrasa_nexus::{store, HubState, VERSION};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A stand-in for GitHub's list of releases: it answers what the test last put there and
/// counts how often it was asked.
#[derive(Clone)]
struct Listing {
    url: String,
    answer: Arc<Mutex<(StatusCode, String)>>,
    asked: Arc<AtomicUsize>,
    agent: Arc<Mutex<Option<String>>>,
}

impl Listing {
    async fn start() -> Listing {
        let answer = Arc::new(Mutex::new((StatusCode::OK, "[]".to_string())));
        let asked = Arc::new(AtomicUsize::new(0));
        let agent = Arc::new(Mutex::new(None));
        let (a, n, ua) = (answer.clone(), asked.clone(), agent.clone());
        let app = axum::Router::new().route(
            "/releases",
            get(move |headers: axum::http::HeaderMap| {
                let (a, n, ua) = (a.clone(), n.clone(), ua.clone());
                async move {
                    n.fetch_add(1, Ordering::SeqCst);
                    *ua.lock().unwrap() = Some(
                        headers
                            .iter()
                            .map(|(k, v)| format!("{k}: {}", v.to_str().unwrap_or("?")))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    a.lock().unwrap().clone()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Listing {
            url,
            answer,
            asked,
            agent,
        }
    }

    fn says(&self, status: StatusCode, body: impl Into<String>) {
        *self.answer.lock().unwrap() = (status, body.into());
    }

    fn publishes(&self, tags: &[&str]) {
        let list: Vec<Value> = tags
            .iter()
            .map(|tag| {
                json!({
                    // As the Release workflow marks them: a version with a label is a
                    // pre-release.
                    "tag_name": tag, "draft": false, "prerelease": tag.contains('-'),
                    "published_at": "2026-12-20T09:00:00Z",
                    "body": format!("What is new in {tag}"),
                    "html_url": format!("https://github.com/quietbytehq/madrasa/releases/tag/{tag}"),
                    "assets": [],
                })
            })
            .collect();
        self.says(StatusCode::OK, Value::Array(list).to_string());
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// A hub that looks (or does not), reading the test's list. `None` without a test database.
async fn hub(looks: bool, listing: &Listing) -> Option<Hub> {
    let db = TestDb::empty().await?;
    let pool = store::connect(&db.url).await.expect("connect hub pool");
    store::migrate(&pool).await.expect("migrate hub");
    let mut cfg = config(&db.url, Some(SETUP_TOKEN));
    cfg.update_check = looks;
    let (state, _) = HubState::new(pool, &cfg).await.expect("hub state");
    state.updates.read_from(&listing.url);
    let router = madrasa_nexus::router(state.clone());
    Some(Hub { db, state, router })
}

/// The tag of a release this hub is older than and is told about: of the same kind as the
/// hub itself (a hub of a plain version, like the one these tests build, is not told about
/// pre-releases; the published image carries its release's label).
fn ahead() -> String {
    let v = madrasa_core::update::Version::parse(VERSION).unwrap();
    let label = if v.has_label() { "-alpha" } else { "" };
    format!("v{}.{}.0{label}", v.major, v.minor + 1)
}

#[tokio::test]
async fn an_administrator_is_told_of_a_newer_hub_with_the_image_to_pull() {
    let listing = Listing::start().await;
    let Some(hub) = hub(true, &listing).await else {
        return;
    };
    let admin = hub.setup().await;

    // Nothing is known, and nobody was asked, until a look is made.
    let (s, known) = hub.get("/system/update", &admin).await;
    assert_eq!(s, StatusCode::OK, "{known}");
    assert_eq!(known["version"], VERSION);
    assert_eq!(known["looks"], true);
    assert_eq!(known["looked_at"], Value::Null);
    assert_eq!(known["newer"], Value::Null);
    assert_eq!(listing.asked(), 0);

    let newer = ahead();
    let tag = newer.trim_start_matches('v');
    listing.publishes(&["v0.1.0", &newer]);
    let (s, told) = hub.post("/system/update/look", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{told}");
    assert_eq!(listing.asked(), 1);
    assert_eq!(told["version"], VERSION);
    assert_eq!(told["problem"], Value::Null);
    assert!(told["looked_at"].is_string(), "{told}");
    assert_eq!(told["newer"]["version"], tag);
    assert_eq!(
        told["newer"]["image"],
        format!("ghcr.io/quietbytehq/madrasa-nexus:{tag}")
    );
    assert_eq!(
        told["newer"]["pull"],
        format!("docker pull ghcr.io/quietbytehq/madrasa-nexus:{tag}")
    );
    assert_eq!(told["newer"]["notes"], format!("What is new in {newer}"));
    assert_eq!(
        told["newer"]["page"],
        format!("https://github.com/quietbytehq/madrasa/releases/tag/{newer}")
    );

    // It is remembered: the console's own question asks nobody again.
    let (_, known) = hub.get("/system/update", &admin).await;
    assert_eq!(known["newer"]["version"], tag);
    assert_eq!(listing.asked(), 1);

    // The request said what asks and nothing about whom: no hub name, no address, no
    // session, no cookie.
    let sent = listing.agent.lock().unwrap().clone().unwrap();
    assert!(sent.contains("user-agent: Madrasa-Nexus/"), "{sent}");
    for private in [
        "Gulshan",
        "hub.example.org",
        "head.office",
        "authorization",
        "cookie",
        &admin,
    ] {
        assert!(!sent.contains(private), "{private} in {sent}");
    }

    // The hub itself is as it was: same version, and nothing in its audit log about it.
    let (_, health) = hub.call(Method::GET, "/health", None, None).await;
    assert_eq!(health["version"], VERSION);
    hub.finish().await;
}

#[tokio::test]
async fn a_hub_on_the_newest_version_is_told_so() {
    let listing = Listing::start().await;
    let Some(hub) = hub(true, &listing).await else {
        return;
    };
    let admin = hub.setup().await;
    listing.publishes(&["v0.1.0", &format!("v{VERSION}")]);
    let (s, told) = hub.post("/system/update/look", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{told}");
    assert!(told["looked_at"].is_string(), "{told}");
    assert_eq!(told["newer"], Value::Null);
    assert_eq!(told["problem"], Value::Null);
    hub.finish().await;
}

#[tokio::test]
async fn only_a_head_office_administrator_is_told_and_may_ask() {
    let listing = Listing::start().await;
    let Some(hub) = hub(true, &listing).await else {
        return;
    };
    let admin = hub.setup().await;
    for (username, permissions) in [
        ("reports.only", json!(["nexus.reports"])),
        ("escrow.only", json!(["nexus.escrow"])),
        ("nothing.yet", json!([])),
    ] {
        let (s, b) = hub
            .post(
                "/users",
                &admin,
                json!({ "username": username, "full_name": "Someone Else",
                        "password": ADMIN_PASSWORD, "permissions": permissions }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{b}");
        let token = hub.login(username, ADMIN_PASSWORD).await;
        let (s, b) = hub.get("/system/update", &token).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{username}: {b}");
        let (s, b) = hub.post("/system/update/look", &token, json!({})).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{username}: {b}");
    }
    for (method, path) in [
        (Method::GET, "/system/update"),
        (Method::POST, "/system/update/look"),
    ] {
        let (s, _) = hub.call(method, path, None, None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{path}");
    }
    // Nobody who was refused made the hub ask.
    assert_eq!(listing.asked(), 0);
    hub.finish().await;
}

#[tokio::test]
async fn a_hub_told_not_to_look_asks_nobody_and_says_so() {
    let listing = Listing::start().await;
    listing.publishes(&[&ahead()]);
    let Some(hub) = hub(false, &listing).await else {
        return;
    };
    let admin = hub.setup().await;
    let (s, told) = hub.post("/system/update/look", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{told}");
    assert_eq!(told["looks"], false);
    assert_eq!(told["newer"], Value::Null);
    assert_eq!(told["looked_at"], Value::Null);
    let (_, known) = hub.get("/system/update", &admin).await;
    assert_eq!(known["looks"], false);
    assert_eq!(listing.asked(), 0);
    hub.finish().await;
}

#[tokio::test]
async fn a_look_that_fails_says_why_and_keeps_what_was_known() {
    let listing = Listing::start().await;
    let Some(hub) = hub(true, &listing).await else {
        return;
    };
    let admin = hub.setup().await;
    let newer = ahead();
    let tag = newer.trim_start_matches('v').to_string();
    listing.publishes(&[&newer]);
    let told = hub.state.updates.look(VERSION).await;
    assert_eq!(told.newer.as_ref().map(|n| n.version.as_str()), Some(&*tag));

    // Asked again at once: what is known is given, and GitHub is left alone.
    listing.says(StatusCode::FORBIDDEN, "rate limit exceeded");
    let (_, again) = hub.post("/system/update/look", &admin, json!({})).await;
    assert_eq!(again["problem"], Value::Null);
    assert_eq!(listing.asked(), 1);
    hub.finish().await;

    // A hub whose look is refused: told why, in words that say what happens next.
    let Some(hub) = self::hub(true, &listing).await else {
        return;
    };
    let admin = hub.setup().await;
    let (s, told) = hub.post("/system/update/look", &admin, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{told}");
    assert_eq!(told["newer"], Value::Null);
    assert_eq!(told["looked_at"], Value::Null);
    let problem = told["problem"].as_str().unwrap();
    assert!(problem.contains("it answered 403"), "{problem}");
    assert!(!problem.contains("rate limit exceeded"), "{problem}");
    hub.finish().await;

    // A list that is not a list, and a list nobody serves.
    let Some(hub) = self::hub(true, &listing).await else {
        return;
    };
    listing.says(StatusCode::OK, "<html>not json</html>");
    let told = hub.state.updates.look(VERSION).await;
    assert_eq!(
        told.problem.as_deref(),
        Some("GitHub's list of versions could not be read.")
    );
    hub.finish().await;
    let Some(hub) = self::hub(true, &listing).await else {
        return;
    };
    hub.state.updates.read_from("http://127.0.0.1:9/releases");
    let told = hub.state.updates.look(VERSION).await;
    let problem = told.problem.unwrap();
    assert!(problem.contains("could not reach GitHub"), "{problem}");
    assert!(problem.contains("NEXUS_UPDATE_CHECK=off"), "{problem}");
    assert_eq!(told.newer, None);
    hub.finish().await;
}
