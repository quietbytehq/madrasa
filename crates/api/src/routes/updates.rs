//! In-app updates, as far as the PC with the school's records is concerned (ADR 0015).
//! Everything but the policy needs `updates.manage`: the desktop shell asks here, with the
//! signed-in person's own session, before it checks, downloads or installs anything, so who
//! may update is decided in the backend and not by which buttons the window shows.

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use madrasa_core::permissions::Permission;

use crate::auth::CurrentUser;
use crate::updates::journal::Who;
use crate::updates::{self, HubBeside, Permit, Policy, Prepare, Prepared, UpdateSettings};
use crate::{ApiResult, AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/updates/policy", get(policy))
        .route("/updates/permit", get(permit))
        .route("/updates/hub", get(hub))
        .route("/updates/settings", get(get_settings).put(put_settings))
        .route("/updates/prepare", post(prepare))
}

type JsonBody<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

/// Public: whether this school's PCs look for a new version by themselves. The shell's
/// daily timer asks it without anyone signed in.
async fn policy(State(state): State<AppState>) -> ApiResult<Json<Policy>> {
    let mut c = state.pool.acquire().await?;
    Ok(Json(updates::policy(&mut c).await?))
}

async fn permit(State(state): State<AppState>, user: CurrentUser) -> ApiResult<Json<Permit>> {
    user.require(Permission::UpdatesManage)?;
    let mut c = state.pool.acquire().await?;
    let settings = updates::load_settings(&mut c, user.user.school_id).await?;
    let backup_ready = crate::backup::can_run_unattended(&mut c, user.user.school_id).await?;
    Ok(Json(Permit {
        may_install: true,
        who: Who {
            user_id: user.user.id,
            name: user.user.full_name.clone(),
        },
        version: state.version,
        daily_check: settings.daily_check,
        backup_ready,
    }))
}

#[derive(Debug, serde::Deserialize)]
struct HubQuery {
    /// The version about to be installed.
    to: String,
}

/// Before installing: does head office's hub run an older version than this one? Asked of
/// the hub now; a school that has joined none, or whose hub does not answer, is told
/// nothing.
async fn hub(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(query): Query<HubQuery>,
) -> ApiResult<Json<HubBeside>> {
    user.require(Permission::UpdatesManage)?;
    let runs = crate::nexus_link::hub_runs(&state).await?;
    Ok(Json(updates::hub_beside(runs, &query.to)))
}

async fn get_settings(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<UpdateSettings>> {
    user.require(Permission::UpdatesManage)?;
    let mut c = state.pool.acquire().await?;
    Ok(Json(
        updates::load_settings(&mut c, user.user.school_id).await?,
    ))
}

async fn put_settings(
    State(state): State<AppState>,
    user: CurrentUser,
    body: JsonBody<UpdateSettings>,
) -> ApiResult<Json<UpdateSettings>> {
    user.require(Permission::UpdatesManage)?;
    let Json(new) = body?;
    Ok(Json(
        updates::save_settings(&state, user.actor(), user.user.school_id, new).await?,
    ))
}

/// The backup before an update: made, waited for and checked. Answers only when it is
/// done, which takes as long as a backup and its check take.
async fn prepare(
    State(state): State<AppState>,
    user: CurrentUser,
    body: JsonBody<Prepare>,
) -> ApiResult<Json<Prepared>> {
    user.require(Permission::UpdatesManage)?;
    let Json(ask) = body?;
    Ok(Json(updates::prepare(&state, &user, ask).await?))
}
