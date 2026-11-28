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

    api::router().merge(web::router()).with_state(state)
}
