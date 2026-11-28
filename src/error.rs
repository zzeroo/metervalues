use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use tracing::error;

#[derive(Debug)]
pub enum AppError {
    Database(sqlx::Error),
    NotFound,
    Conflict,
    /// Failed to render an HTML template (server-side rendering).
    Render,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db_error) = &error
            && db_error.code().as_deref() == Some("23505")
        {
            return Self::Conflict;
        }

        Self::Database(error)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            Self::Database(error) => {
                error!("Database error: {:?}", error);

                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "internal_server_error",
                    }),
                )
                    .into_response()
            }

            Self::NotFound => (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse { error: "not_found" }),
            )
                .into_response(),

            Self::Conflict => (
                StatusCode::CONFLICT,
                Json(ErrorResponse { error: "conflict" }),
            )
                .into_response(),

            Self::Render => {
                error!("Template rendering failed");

                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "internal_server_error",
                    }),
                )
                    .into_response()
            }
        }
    }
}

impl From<askama::Error> for AppError {
    fn from(_error: askama::Error) -> Self {
        Self::Render
    }
}
