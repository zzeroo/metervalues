//! Server-rendered usage sections (Phase 5).

use askama::Template;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use chrono::Datelike;
use sqlx::PgPool;

use crate::{
    db,
    usage::ReadingPoint,
    web::usage_view::{UsageView, meter_charts, usage_view},
};

#[derive(Template)]
#[template(path = "partials/usage_section.html")]
struct UsageSectionTemplate {
    v: UsageView,
    charts: crate::web::usage_view::MeterCharts,
}

/// Render `#usage-{meter_id}`; `Ok(None)` if meter doesn't exist.
/// Fragment rendering can't meaningfully fail here.
pub async fn render_usage_section(db: &PgPool, meter_id: i64) -> Result<Option<String>, String> {
    let Some(meter) = db::get_meter(db, meter_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };

    let instances = db::list_meter_instances(db, meter_id)
        .await
        .map_err(|e| e.to_string())?;

    let mut per_instance: Vec<(rust_decimal::Decimal, Vec<ReadingPoint>)> = Vec::new();
    for instance in &instances {
        let readings = db::list_readings(db, instance.id)
            .await
            .map_err(|e| e.to_string())?;
        let points = readings
            .iter()
            .map(|r| ReadingPoint {
                date: r.reading_date,
                value: r.value,
            })
            .collect::<Vec<_>>();
        per_instance.push((instance.initial_reading, points));
    }

    let today = chrono::Local::now().date_naive();
    let current_year = today.year();

    let view = usage_view(meter.id, &meter.name, &meter.unit, today, &per_instance);
    let charts = meter_charts(
        meter.id,
        &meter.name,
        &meter.unit,
        current_year,
        today.month(),
        &per_instance,
    );

    let html = UsageSectionTemplate { v: view, charts }
        .render()
        .map_err(|e| e.to_string())?;
    Ok(Some(html))
}

/// `GET /ui/meters/{meter_id}/usage` -> `#usage-{id}` fragment.
pub async fn usage_route(
    State(state): State<crate::state::AppState>,
    Path(meter_id): Path<i64>,
) -> Response {
    match render_usage_section(&state.db, meter_id).await {
        Ok(Some(html)) => Html(html).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, Html(String::new())).into_response(),
        Err(_e) => (StatusCode::INTERNAL_SERVER_ERROR, Html(String::new())).into_response(),
    }
}
