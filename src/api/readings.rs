use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use crate::models::{CreateReading, ReadingResponse};
use crate::{db, error::AppError, state::AppState};

pub async fn create_reading(
    State(state): State<AppState>,
    Path(meter_instance_id): Path<i64>,
    Json(request): Json<CreateReading>,
) -> Result<(StatusCode, Json<ReadingResponse>), AppError> {
    if !db::meter_instance_exists(&state.db, meter_instance_id).await? {
        return Err(AppError::NotFound);
    }

    let reading = db::create_reading(&state.db, meter_instance_id, &request).await?;

    Ok((StatusCode::CREATED, Json(reading)))
}

pub async fn get_readings(
    State(state): State<AppState>,
    Path(meter_instance_id): Path<i64>,
) -> Result<Json<Vec<ReadingResponse>>, AppError> {
    let readings = db::list_readings(&state.db, meter_instance_id).await?;

    Ok(Json(readings))
}
