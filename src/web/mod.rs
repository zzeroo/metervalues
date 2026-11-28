//! Server-driven HTML pages (SSR) + htmx-fragment endpoints.
//!
//! PHASE 2: read-only full pages `GET /` + `GET /meters/{id}` (askama), old
//! vanilla pages kept in parallel. PHASE 3: htmx mutations `/ui/*` returning
//! HTML fragments (+ `hx-swap-oob`, `HX-Trigger`, `HX-Redirect`, PRG
//! fallback). Phase 4: CSV import `/ui/import/*` (multipart + hx-encoding,
//! reuses `crate::import`, raw `/api/import/*` kept). No server-rendered
//! usage chart yet (Phase 5). Kept separate from `crate::api` (JSON) and
//! `crate::db`.

pub mod imports;
pub mod pages;
pub mod ui;
pub mod usage;
pub mod usage_view;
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
        // Phase 4: CSV import over htmx + multipart
        .route("/ui/import/meters", post(imports::import_meters))
        .route(
            "/ui/import/meter-instances",
            post(imports::import_meter_instances),
        )
        .route("/ui/import/readings", post(imports::import_readings))
        // Phase 5: server-rendered usage fragment
        .route("/ui/meters/{meter_id}/usage", get(usage::usage_route))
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
