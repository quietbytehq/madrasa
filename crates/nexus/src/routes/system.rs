//! About the hub itself: whether a newer one is published (update.rs, ADR 0015 §7).
//! Nothing here changes the hub; it is replaced by deploying a newer image.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::auth::CurrentHubUser;
use crate::permissions::HubPermission;
use crate::update::Report;
use crate::{HubResult, HubState};

pub fn router() -> Router<HubState> {
    Router::new()
        .route("/system/update", get(known))
        .route("/system/update/look", post(look))
}

/// What the hub knows now, without asking anyone (`nexus.admin`).
async fn known(State(state): State<HubState>, current: CurrentHubUser) -> HubResult<Json<Report>> {
    current.require(HubPermission::Admin)?;
    Ok(Json(state.updates.report(state.version)))
}

/// "Check now": read the list of releases and answer with what it says (`nexus.admin`).
/// On a hub that does not look (`NEXUS_UPDATE_CHECK=off`) nothing is read.
async fn look(State(state): State<HubState>, current: CurrentHubUser) -> HubResult<Json<Report>> {
    current.require(HubPermission::Admin)?;
    Ok(Json(state.updates.look(state.version).await))
}
