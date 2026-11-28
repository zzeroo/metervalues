use axum::Router;
use sqlx::PgPool;

mod api;
mod db;
mod error;
pub mod import;
mod models;
mod state;
pub mod usage;
pub mod web;

pub fn create_app(db: PgPool) -> Router {
    let state = state::AppState { db };

    api::router()
        .merge(web::router())
        // no inline scripts/styles; self-hosted assets only. `hx-on` not used.
        .layer(tower_http::set_header::SetResponseHeaderLayer::if_not_present(
            axum::http::header::CONTENT_SECURITY_POLICY,
            axum::http::HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self';                  img-src 'self' data:; font-src 'self'; base-uri 'self'; form-action 'self'",
            ),
        ))
        // responses can vary on htmx vs plain requests (PRG vs fragment)
        .layer(tower_http::set_header::SetResponseHeaderLayer::if_not_present(
            axum::http::header::VARY,
            axum::http::HeaderValue::from_static("HX-Request"),
        ))
        .with_state(state)
}
