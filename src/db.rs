//! Shared database access layer.
//!
//! Pure persistence: no HTTP, no rendering. SQL is unchanged from the
//! original handlers; both the JSON API (`crate::api`) and the server-rendered
//! web layer (`crate::web`, added in later phases) call these functions.
//!
//! `Conflict` mapping (`sqlx` error `23505`) is NOT done here; callers wrap
//! `sqlx::Error` with `crate::error::AppError`.

use chrono::NaiveDate;
use sqlx::PgPool;

use crate::models::{
    CreateMeter, CreateMeterInstance, CreateReading, ExchangeMeterInstance, Meter, MeterInstance,
    ReadingResponse,
};

// ---------------------------------------------------------------------------
// meters
// ---------------------------------------------------------------------------

pub async fn list_meters(db: &PgPool) -> Result<Vec<Meter>, sqlx::Error> {
    sqlx::query_as::<_, Meter>(
        r#"
        SELECT id, name, unit
        FROM meters
        ORDER BY id
        "#,
    )
    .fetch_all(db)
    .await
}

pub async fn get_meter(db: &PgPool, meter_id: i64) -> Result<Option<Meter>, sqlx::Error> {
    sqlx::query_as::<_, Meter>(
        r#"
        SELECT id, name, unit
        FROM meters
        WHERE id = $1
        "#,
    )
    .bind(meter_id)
    .fetch_optional(db)
    .await
}

pub async fn create_meter(db: &PgPool, req: &CreateMeter) -> Result<Meter, sqlx::Error> {
    sqlx::query_as::<_, Meter>(
        r#"
        INSERT INTO meters (name, unit)
        VALUES ($1, $2)
        RETURNING id, name, unit
        "#,
    )
    .bind(&req.name)
    .bind(&req.unit)
    .fetch_one(db)
    .await
}

pub async fn meter_exists(db: &PgPool, meter_id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM meters
            WHERE id = $1
        )
        "#,
    )
    .bind(meter_id)
    .fetch_one(db)
    .await
}

/// Delete a meter and all its instances and readings in one transaction.
/// Returns `false` if the meter did not exist.
pub async fn delete_meter(db: &PgPool, meter_id: i64) -> Result<bool, sqlx::Error> {
    let mut transaction = db.begin().await?;

    sqlx::query(
        r#"
        DELETE FROM readings
        WHERE meter_instance_id IN (
            SELECT id
            FROM meter_instances
            WHERE meter_id = $1
        )
        "#,
    )
    .bind(meter_id)
    .execute(&mut *transaction)
    .await?;

    sqlx::query(
        r#"
        DELETE FROM meter_instances
        WHERE meter_id = $1
        "#,
    )
    .bind(meter_id)
    .execute(&mut *transaction)
    .await?;

    let deleted_meter = sqlx::query(
        r#"
        DELETE FROM meters
        WHERE id = $1
        "#,
    )
    .bind(meter_id)
    .execute(&mut *transaction)
    .await?;

    if deleted_meter.rows_affected() == 0 {
        // Nothing was actually removed; roll back to be safe.
        transaction.rollback().await?;
        return Ok(false);
    }

    transaction.commit().await?;

    Ok(true)
}

// ---------------------------------------------------------------------------
// meter_instances
// ---------------------------------------------------------------------------

pub async fn list_meter_instances(
    db: &PgPool,
    meter_id: i64,
) -> Result<Vec<MeterInstance>, sqlx::Error> {
    sqlx::query_as::<_, MeterInstance>(
        r#"
        SELECT
            id,
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at,
            removed_at
        FROM meter_instances
        WHERE meter_id = $1
        ORDER BY installed_at
        "#,
    )
    .bind(meter_id)
    .fetch_all(db)
    .await
}

pub async fn meter_instance_exists(
    db: &PgPool,
    meter_instance_id: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM meter_instances
            WHERE id = $1
        )
        "#,
    )
    .bind(meter_instance_id)
    .fetch_one(db)
    .await
}

pub async fn create_meter_instance(
    db: &PgPool,
    meter_id: i64,
    req: &CreateMeterInstance,
) -> Result<MeterInstance, sqlx::Error> {
    sqlx::query_as::<_, MeterInstance>(
        r#"
        INSERT INTO meter_instances (
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at
        )
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            id,
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at,
            removed_at
        "#,
    )
    .bind(meter_id)
    .bind(&req.meter_number)
    .bind(req.initial_reading)
    .bind(req.initial_reading_date)
    .bind(req.installed_at)
    .fetch_one(db)
    .await
}

pub async fn remove_meter_instance(
    db: &PgPool,
    meter_instance_id: i64,
    removed_at: NaiveDate,
) -> Result<Option<MeterInstance>, sqlx::Error> {
    sqlx::query_as::<_, MeterInstance>(
        r#"
        UPDATE meter_instances
        SET removed_at = $1
        WHERE id = $2
        RETURNING
            id,
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at,
            removed_at,
            created_at
        "#,
    )
    .bind(removed_at)
    .bind(meter_instance_id)
    .fetch_optional(db)
    .await
}

/// Remove an active instance and insert its replacement in one transaction.
/// Returns `None` if the old instance does not exist or is already removed.
/// On any error (e.g. duplicate `meter_number`, second active instance) the
/// transaction is rolled back and the old instance is left untouched.
pub async fn exchange_meter_instance(
    db: &PgPool,
    old_meter_instance_id: i64,
    req: &ExchangeMeterInstance,
) -> Result<Option<MeterInstance>, sqlx::Error> {
    let mut transaction = db.begin().await?;

    let meter_id: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT meter_id
        FROM meter_instances
        WHERE id = $1
          AND removed_at IS NULL
        "#,
    )
    .bind(old_meter_instance_id)
    .fetch_optional(&mut *transaction)
    .await?;

    let Some(meter_id) = meter_id else {
        transaction.rollback().await?;
        return Ok(None);
    };

    sqlx::query(
        r#"
        UPDATE meter_instances
        SET removed_at = $1
        WHERE id = $2
        "#,
    )
    .bind(req.removed_at)
    .bind(old_meter_instance_id)
    .execute(&mut *transaction)
    .await?;

    let new_meter_instance = sqlx::query_as::<_, MeterInstance>(
        r#"
        INSERT INTO meter_instances (
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at
        )
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            id,
            meter_id,
            meter_number,
            initial_reading,
            initial_reading_date,
            installed_at,
            removed_at,
            created_at
        "#,
    )
    .bind(meter_id)
    .bind(&req.meter_number)
    .bind(req.initial_reading)
    .bind(req.initial_reading_date)
    .bind(req.installed_at)
    .fetch_one(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok(Some(new_meter_instance))
}

// ---------------------------------------------------------------------------
// readings
// ---------------------------------------------------------------------------

pub async fn list_readings(
    db: &PgPool,
    meter_instance_id: i64,
) -> Result<Vec<ReadingResponse>, sqlx::Error> {
    sqlx::query_as::<_, ReadingResponse>(
        r#"
        SELECT
            id,
            meter_instance_id,
            reading_date,
            value
        FROM readings
        WHERE meter_instance_id = $1
        ORDER BY reading_date ASC
        "#,
    )
    .bind(meter_instance_id)
    .fetch_all(db)
    .await
}

pub async fn create_reading(
    db: &PgPool,
    meter_instance_id: i64,
    req: &CreateReading,
) -> Result<ReadingResponse, sqlx::Error> {
    sqlx::query_as::<_, ReadingResponse>(
        r#"
        INSERT INTO readings (
            meter_instance_id,
            reading_date,
            value
        )
        VALUES ($1, $2, $3)
        RETURNING
            id,
            meter_instance_id,
            reading_date,
            value
        "#,
    )
    .bind(meter_instance_id)
    .bind(req.reading_date)
    .bind(req.value)
    .fetch_one(db)
    .await
}
