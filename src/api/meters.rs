use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use crate::{
    db,
    error::AppError,
    models::{
        CreateMeter, CreateMeterInstance, ExchangeMeterInstance, Meter, MeterInstance,
        RemoveMeterInstance,
    },
    state::AppState,
};

pub async fn get_meters(State(state): State<AppState>) -> Result<Json<Vec<Meter>>, AppError> {
    let meters = db::list_meters(&state.db).await?;

    Ok(Json(meters))
}

pub async fn create_meter_instance(
    State(state): State<AppState>,
    Path(meter_id): Path<i64>,
    Json(payload): Json<CreateMeterInstance>,
) -> Result<(StatusCode, Json<MeterInstance>), AppError> {
    if !db::meter_exists(&state.db, meter_id).await? {
        return Err(AppError::NotFound);
    }

    let meter_instance = db::create_meter_instance(&state.db, meter_id, &payload).await?;

    Ok((StatusCode::CREATED, Json(meter_instance)))
}

pub async fn get_meter_instances(
    State(state): State<AppState>,
    Path(meter_id): Path<i64>,
) -> Result<Json<Vec<MeterInstance>>, AppError> {
    let instances = db::list_meter_instances(&state.db, meter_id).await?;

    Ok(Json(instances))
}

pub async fn remove_meter_instance(
    State(state): State<AppState>,
    Path(meter_instance_id): Path<i64>,
    Json(request): Json<RemoveMeterInstance>,
) -> Result<Json<MeterInstance>, AppError> {
    let meter_instance =
        db::remove_meter_instance(&state.db, meter_instance_id, request.removed_at)
            .await?
            .ok_or(AppError::NotFound)?;

    Ok(Json(meter_instance))
}

pub async fn exchange_meter_instance(
    State(state): State<AppState>,
    Path(old_meter_instance_id): Path<i64>,
    Json(request): Json<ExchangeMeterInstance>,
) -> Result<(StatusCode, Json<MeterInstance>), AppError> {
    let new_meter_instance =
        db::exchange_meter_instance(&state.db, old_meter_instance_id, &request)
            .await?
            .ok_or(AppError::NotFound)?;

    Ok((StatusCode::CREATED, Json(new_meter_instance)))
}

pub async fn create_meter(
    State(state): State<AppState>,
    Json(request): Json<CreateMeter>,
) -> Result<(StatusCode, Json<Meter>), AppError> {
    let meter = db::create_meter(&state.db, &request).await?;

    Ok((StatusCode::CREATED, Json(meter)))
}

pub async fn get_meter(
    State(state): State<AppState>,
    Path(meter_id): Path<i64>,
) -> Result<Json<Meter>, AppError> {
    let meter = db::get_meter(&state.db, meter_id)
        .await?
        .ok_or(AppError::NotFound)?;

    Ok(Json(meter))
}

pub async fn delete_meter(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    if !db::delete_meter(&state.db, id).await? {
        return Err(AppError::NotFound);
    }

    Ok(StatusCode::NO_CONTENT)
}
