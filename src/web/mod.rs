//! Server-driven HTML pages (SSR) + htmx-fragment endpoints.
//!
//! PHASE 2: read-only full pages `GET /` + `GET /meters/{id}` (askama), old
//! vanilla pages kept in parallel. PHASE 3: htmx mutations `/ui/*` returning
//! HTML fragments (+ `hx-swap-oob`, `HX-Trigger`, `HX-Redirect`, PRG
//! fallback). No server-rendered usage chart yet (Phase 5). CSV import
//! `/ui/import/*` is Phase 4. Kept separate from `crate::api` (JSON) and
//! `crate::db`.

pub mod pages;
pub mod ui;
pub mod views;

use axum::{
    Router,
    routing::{delete, get, patch, post},
};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        // read-only pages
        .route("/", get(pages::dashboard))
        .route("/meters/{id}", get(pages::meter_detail))
        // Phase 3: htmx mutations -> /ui fragments
        .route("/ui/meters", post(ui::create_meter))
        .route("/ui/meters/{id}", delete(ui::delete_meter))
        .route(
            "/ui/meters/{meter_id}/instances",
            post(ui::create_meter_instance),
        )
        .route("/ui/meter-instances/{id}", patch(ui::remove_meter_instance))
        .route(
            "/ui/meter-instances/{old_meter_instance_id}/exchange",
            post(ui::exchange_meter_instance),
        )
        .route(
            "/ui/meter-instances/{meter_instance_id}/readings",
            post(ui::create_reading),
        )
}
