use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use madrasa_core::edition::Feature;
use madrasa_core::password::{hash_password, validate_password, verify_password};
use madrasa_core::session_token;
use madrasa_db::{directory, roles, schools, sessions, users};

use crate::directory::DirectoryError;
use serde::{Deserialize, Serialize};

use crate::auth::CurrentUser;
use crate::routes::UserSummary;
use crate::{ApiError, ApiResult, AppState};

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub expires_at: DateTime<Utc>,
    pub user: UserSummary,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub user: UserSummary,
    pub permissions: Vec<&'static str>,
}

/// What the login screen needs before anyone is signed in. Mirrored by `AuthOptions`.
#[derive(Debug, Serialize)]
pub struct AuthOptions {
    pub directory_login: bool,
    pub directory_hint: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/options", get(options))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/password", post(change_own_password))
}

/// What a login is told when the username is not an account: exactly what a wrong password
/// on a real account is told, at the same cost.
async fn unknown_user(
    state: &AppState,
    username: &str,
    password: &str,
    now: DateTime<Utc>,
) -> ApiError {
    let (unknown, lockout) = (state.unknown_logins.clone(), state.lockout);
    let (username, password) = (username.to_string(), password.to_string());
    match computing(move || unknown.refuse(&lockout, &username, &password, now)).await {
        Ok(true) => ApiError::account_locked(),
        Ok(false) => ApiError::invalid_credentials(),
        Err(e) => e,
    }
}

/// Checking a password is a fraction of a second of pure computing, on purpose. It is done
/// on a thread of its own and with no database connection held: six people signing in at
/// the same moment then keep neither the threads that answer requests nor the connections
/// from everybody else (ADR 0014).
///
/// One check takes a processor and 19 MB while it runs, so only as many run at one time
/// as the computer has processors ([`checks_at_once`]); the next one waits its turn. (On
/// the request threads their number was bounded by the number of those threads.)
async fn computing<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    static TURNS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    let _turn = TURNS
        .get_or_init(|| tokio::sync::Semaphore::new(checks_at_once()))
        .acquire()
        .await
        .map_err(|_| ApiError::internal())?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::internal())
}

/// How many passwords are checked at one time: one for each processor, two at least.
fn checks_at_once() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().max(2))
}

async fn options(State(state): State<AppState>) -> ApiResult<Json<AuthOptions>> {
    let mut conn = state.pool.acquire().await?;
    let mut out = AuthOptions {
        directory_login: false,
        directory_hint: String::new(),
    };
    if state.has_feature(Feature::DirectoryLogin) {
        if let Some(school) = schools::current(&mut conn).await? {
            let cfg = directory::config(&mut conn, school.id).await?;
            out.directory_login = cfg.enabled;
            out.directory_hint = cfg.login_hint;
        }
    }
    Ok(Json(out))
}

async fn login(
    State(state): State<AppState>,
    body: Result<Json<LoginRequest>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<LoginResponse>> {
    let Json(req) = body?;
    let mut conn = state.pool.acquire().await?;
    // Lite: one school. Standard+ will take the school from the request/host.
    let school = schools::current(&mut conn)
        .await?
        .ok_or_else(ApiError::invalid_credentials)?;
    let user = users::find_by_username(&mut conn, school.id, &req.username).await?;
    let now = Utc::now();

    // Standard stage 8: an enabled directory authenticates everyone except local accounts.
    let directory_cfg = if state.has_feature(Feature::DirectoryLogin) {
        Some(directory::config(&mut conn, school.id).await?).filter(|c| c.enabled)
    } else {
        None
    };
    let local = user.as_ref().is_some_and(|u| u.auth_source == "local");
    if let (Some(cfg), false) = (directory_cfg, local) {
        if let Some(u) = &user {
            if state.lockout.is_locked(u.locked_until, now) {
                return Err(ApiError::account_locked());
            }
        }
        let bind_password = directory::bind_password(&mut conn, &state.hlc, school.id)
            .await?
            .unwrap_or_default();
        // The directory is asked over the network, for up to ten seconds: with no database
        // connection held meanwhile.
        drop(conn);
        let found = state
            .directory
            .authenticate(&cfg, &bind_password, req.username.trim(), &req.password)
            .await;
        let dir_user = match found {
            Ok(d) => d,
            Err(DirectoryError::NotFound) if user.is_none() => {
                return Err(unknown_user(&state, &req.username, &req.password, now).await);
            }
            Err(DirectoryError::BadPassword) | Err(DirectoryError::NotFound) => {
                if let Some(u) = &user {
                    let mut conn = state.pool.acquire().await?;
                    let next = state
                        .lockout
                        .after_failure(u.failed_login_count.max(0) as u32, now);
                    users::record_failed_login(
                        &mut conn,
                        &state.hlc,
                        u.id,
                        next.failed_count as i32,
                        next.locked_until,
                    )
                    .await?;
                    if next.locked_until.is_some() {
                        return Err(ApiError::account_locked());
                    }
                }
                return Err(ApiError::invalid_credentials());
            }
            Err(e) => {
                tracing::warn!(error = %e, "directory login failed");
                return Err(ApiError::directory_unavailable());
            }
        };
        if dir_user.disabled {
            return Err(ApiError::account_inactive());
        }
        let Some(role_code) = cfg.role_for(&dir_user.groups) else {
            return Err(ApiError::account_inactive());
        };
        // One connection for the rest (the role, then the transaction on the same one): a
        // sign-in never holds one connection while it waits for a second.
        let mut conn = state.pool.acquire().await?;
        let role = roles::find_by_code(&mut conn, school.id, &role_code)
            .await
            .map_err(|_| ApiError::account_inactive())?;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let user = users::upsert_directory_user(
            &mut tx,
            &state.hlc,
            school.id,
            req.username.trim(),
            &dir_user.full_name,
            dir_user.email.as_deref(),
            &dir_user.dn,
        )
        .await?;
        if !user.is_active {
            return Err(ApiError::account_inactive());
        }
        roles::set_role(
            &mut tx,
            &state.hlc,
            madrasa_db::Actor::system_for(school.id),
            user.id,
            &role,
        )
        .await?;
        users::record_successful_login(&mut tx, &state.hlc, user.id).await?;
        let token = session_token::generate();
        let expires_at = now + session_token::default_lifetime();
        sessions::create(&mut tx, &state.hlc, &user, &token.hash, expires_at).await?;
        let role_codes = roles::codes_for_user(&mut tx, user.id).await?;
        tx.commit().await?;
        return Ok(Json(LoginResponse {
            token: token.token,
            expires_at,
            user: UserSummary::from_user(&user, role_codes),
        }));
    }

    drop(conn);
    let Some(user) = user else {
        return Err(unknown_user(&state, &req.username, &req.password, now).await);
    };
    if state.lockout.is_locked(user.locked_until, now) {
        return Err(ApiError::account_locked());
    }
    let right = {
        let (password, hash) = (req.password.clone(), user.password_hash.clone());
        computing(move || verify_password(&password, &hash)).await?
    };
    let mut conn = state.pool.acquire().await?;
    // A disabled account is only told so once the password is right: with a wrong password
    // it answers like any other account, so the login screen does not confirm that the
    // username exists.
    if !right {
        let next = state
            .lockout
            .after_failure(user.failed_login_count.max(0) as u32, now);
        users::record_failed_login(
            &mut conn,
            &state.hlc,
            user.id,
            next.failed_count as i32,
            next.locked_until,
        )
        .await?;
        return Err(if next.locked_until.is_some() {
            ApiError::account_locked()
        } else {
            ApiError::invalid_credentials()
        });
    }
    if !user.is_active {
        return Err(ApiError::account_inactive());
    }

    users::record_successful_login(&mut conn, &state.hlc, user.id).await?;
    let token = session_token::generate();
    let expires_at = now + session_token::default_lifetime();
    sessions::create(&mut conn, &state.hlc, &user, &token.hash, expires_at).await?;
    let role_codes = roles::codes_for_user(&mut conn, user.id).await?;
    Ok(Json(LoginResponse {
        token: token.token,
        expires_at,
        user: UserSummary::from_user(&user, role_codes),
    }))
}

async fn logout(
    State(state): State<AppState>,
    current: CurrentUser,
) -> ApiResult<axum::http::StatusCode> {
    let mut conn = state.pool.acquire().await?;
    sessions::revoke(&mut conn, &state.hlc, &current.session).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn me(current: CurrentUser) -> Json<MeResponse> {
    Json(MeResponse {
        user: UserSummary::from_user(&current.user, current.roles.clone()),
        permissions: current.permissions.codes(),
    })
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// Change one's own password: the current one is asked for, the new one must meet the usual
/// rule, and every other session of the user is ended. Until v0.5.1 only an administrator
/// could set a password, so the administrator knew everyone's.
async fn change_own_password(
    State(state): State<AppState>,
    current: CurrentUser,
    body: Result<Json<ChangePasswordRequest>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<axum::http::StatusCode> {
    let Json(req) = body?;
    if current.user.auth_source != "local" {
        return Err(ApiError::validation(
            "This login is checked by the school's directory. Change the password there.",
        ));
    }
    let now = Utc::now();
    let mut tx = state.pool.begin().await?;
    // Read again inside the transaction: the lock and the hash as they are now.
    let user = users::get(&mut tx, current.user.id).await?;
    if state.lockout.is_locked(user.locked_until, now) {
        return Err(ApiError::account_locked());
    }
    if !verify_password(&req.current_password, &user.password_hash) {
        // Counted like a failed login, so a session left open cannot be used to guess.
        let next = state
            .lockout
            .after_failure(user.failed_login_count.max(0) as u32, now);
        users::record_failed_login(
            &mut tx,
            &state.hlc,
            user.id,
            next.failed_count as i32,
            next.locked_until,
        )
        .await?;
        tx.commit().await?;
        return Err(ApiError::validation("The current password is not right."));
    }
    validate_password(&req.new_password)
        .map_err(|e| ApiError::validation(format!("New password: {e}.")))?;
    if req.new_password == req.current_password {
        return Err(ApiError::validation(
            "The new password must be different from the current one.",
        ));
    }
    let hash = hash_password(&req.new_password)?;
    users::set_password(&mut tx, &state.hlc, current.actor(), user.id, &hash).await?;
    sessions::revoke_all_for_user(&mut tx, &state.hlc, user.id, Some(current.session.id)).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    /// Forty people signing in at the same moment: their passwords are checked a few at a
    /// time (forty at once would be 760 MB and every processor), and no thread that answers
    /// requests does any of it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn passwords_are_checked_a_few_at_a_time_and_off_the_request_threads() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let request_threads = Arc::new(AtomicUsize::new(0));
        let mut all = Vec::new();
        for _ in 0..40 {
            let (now, most, request_threads) = (now.clone(), most.clone(), request_threads.clone());
            all.push(tokio::spawn(async move {
                computing(move || {
                    most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    if tokio::runtime::Handle::try_current().is_ok()
                        && std::thread::current().name() == Some("tokio-runtime-worker")
                    {
                        request_threads.fetch_add(1, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(15));
                    now.fetch_sub(1, Ordering::SeqCst);
                })
                .await
            }));
        }
        for one in all {
            assert!(one.await.unwrap().is_ok());
        }
        let most = most.load(Ordering::SeqCst);
        assert!(
            (1..=checks_at_once()).contains(&most),
            "{most} at one time; {} allowed",
            checks_at_once()
        );
        assert_eq!(request_threads.load(Ordering::SeqCst), 0);
    }
}
