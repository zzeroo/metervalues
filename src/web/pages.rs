//! Full-page handlers (read-only, Phase 2).

use askama::Template;
use axum::{
    extract::{Path, State},
    response::Html,
};

use crate::{
    db,
    error::AppError,
    state::AppState,
    web::views::{
        self, DashboardView, MeterCard, MeterDetailView, ReadingRow, sort_instances,
        sort_readings_newest_first,
    },
};

// ---------------------------------------------------------------------------
// Templates
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "pages/dashboard.html")]
struct DashboardTemplate {
    v: DashboardView,
}

#[derive(Template)]
#[template(path = "pages/meter_detail.html")]
struct MeterDetailTemplate {
    v: MeterDetailView,
}

fn render<T: Template>(tpl: T) -> Result<Html<String>, AppError> {
    Ok(Html(tpl.render()?))
}

fn today() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

pub async fn dashboard(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let meters = db::list_meters(&state.db).await?;

    let mut usages: Vec<String> = Vec::new();
    for meter in &meters {
        if let Ok(Some(html)) = crate::web::usage::render_usage_section(&state.db, meter.id).await {
            usages.push(html);
        }
    }

    let view = DashboardView {
        meters: meters.iter().map(MeterCard::from_meter).collect(),
        today: today(),
        usages,
    };

    render(DashboardTemplate { v: view })
}

pub async fn meter_detail(
    State(state): State<AppState>,
    Path(meter_id): Path<i64>,
) -> Result<Html<String>, AppError> {
    let meter = db::get_meter(&state.db, meter_id)
        .await?
        .ok_or(AppError::NotFound)?;

    let instances = db::list_meter_instances(&state.db, meter_id).await?;

    let rows = instances
        .iter()
        .map(views::InstanceRow::from_instance)
        .collect::<Vec<_>>();
    let rows = sort_instances(rows);
    let has_active = rows.iter().any(|r| r.active);

    // Build the readings table across all instances (newest first),
    // mirroring the current `meter.js` behaviour.
    let mut readings: Vec<ReadingRow> = Vec::new();
    for instance in &instances {
        let instance_readings = db::list_readings(&state.db, instance.id).await?;
        for r in instance_readings {
            readings.push(ReadingRow {
                reading_date: views::fmt_date(r.reading_date),
                meter_number: instance.meter_number.clone(),
                value: views::fmt_decimal(r.value),
            });
        }
    }
    let readings = sort_readings_newest_first(readings);

    let meter_card = MeterCard::from_meter(&meter);
    let active_instance_id = instances
        .iter()
        .find(|i| i.removed_at.is_none())
        .map(|i| i.id);

    let reading_form = active_instance_id.map(|id| views::ReadingFormView {
        active_instance_id: id,
        unit: meter_card.unit.clone(),
        today: today(),
        error: None,
        oob: false,
    });

    let view = MeterDetailView {
        meter: meter_card,
        instances: rows,
        readings,
        has_active,
        today: today(),
        reading_form,
    };

    render(MeterDetailTemplate { v: view })
}
