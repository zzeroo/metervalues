//! Server-driven HTML pages (SSR) + htmx-fragment endpoints.
//!
//! PHASE 2 (this module, so far): read-only full pages `GET /` and
//! `GET /meters/{id}`, rendered with askama, old vanilla pages kept in
//! parallel. No mutations yet (Phase 3 `/ui/*`), no server-rendered usage
//! chart yet (Phase 5). Kept fully separate from `crate::api` (JSON) and
//! `crate::db`.

pub mod pages;
pub mod views;

use axum::{Router, routing::get};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(pages::dashboard))
        .route("/meters/{id}", get(pages::meter_detail))
}
