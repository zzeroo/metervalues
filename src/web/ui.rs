//! htmx mutation endpoints (`/ui/*`) — Phase 3.
//!
//! Server-driven HTML fragments; no JSON. Success returns a re-rendered
//! fragment (+ `hx-swap-oob` extras) with `HX-Trigger` toasts. On
//! DB conflict / check violations the CURRENT state is re-rendered
//! unchanged + an error toast; nothing half-applied (handlers are
//! transactional in `crate::db`). Non-htmx requests get Post/Redirect/Get
//! (PRG) when `HX-Request` is absent, for no-JS progressive enhancement.
//!
//! htmx only swaps 2xx by default; we return 200 for recoverable errors
//! with a rendered message rather than relying on error-status swapping.

use askama::Template;
use axum::{
    Form,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::Deserialize;

use crate::{
    db,
    models::{CreateMeter, CreateMeterInstance, CreateReading, ExchangeMeterInstance},
    state::AppState,
    web::views::{self, MeterCard, MetersListView, ReadingFormView, ReadingsView, sort_instances},
};

pub(crate) const HX_REQUEST: &str = "HX-Request";
pub(crate) const HX_TRIGGER: &str = "HX-Trigger";
const HX_REDIRECT: &str = "HX-Redirect";

fn today() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

pub(crate) fn is_hx(headers: &HeaderMap) -> bool {
    headers.contains_key(HX_REQUEST)
}

fn render<T: Template>(tpl: T) -> Result<String, Box<Response>> {
    tpl.render().map_err(|_| {
        Box::new(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html("<p class=\"form-error\">render error</p>".to_string()),
            )
                .into_response(),
        )
    })
}

/// 2xx + rendered body + `HX-Trigger` toast. `trigger_json` e.g.
/// `{"showToast":{"message":"...","kind":"ok"}}`.
pub(crate) fn ok_html(body: String, trigger_json: &str) -> Response {
    (StatusCode::OK, [(HX_TRIGGER, trigger_json)], Html(body)).into_response()
}

pub(crate) fn toast(message: &str, kind: &str) -> String {
    serde_json::json!({ "showToast": { "message": message, "kind": kind } }).to_string()
}

fn sqlx_is_unique(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

// ---------------------------------------------------------------------------
// templates
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "partials/meters_list.html")]
struct MetersListTemplate {
    v: MetersListView,
}

#[derive(Template)]
#[template(path = "partials/meter_instances_section.html")]
struct InstancesSectionTemplate {
    v: views::InstancesSection,
}

#[derive(Template)]
#[template(path = "partials/reading_form.html")]
struct ReadingFormTemplate {
    form: ReadingFormView,
}

#[derive(Template)]
#[template(path = "partials/readings.html")]
struct ReadingsTemplate {
    v: ReadingsView,
}

// ---------------------------------------------------------------------------
// fragment rendering helpers
// ---------------------------------------------------------------------------

pub(crate) async fn render_meters_list(db: &sqlx::PgPool) -> Result<String, Box<Response>> {
    let meters = db::list_meters(db).await.map_err(db_err)?;
    render(MetersListTemplate {
        v: MetersListView {
            meters: meters.iter().map(MeterCard::from_meter).collect(),
        },
    })
}

pub(crate) async fn render_instances_section(
    db: &sqlx::PgPool,
    meter_id: i64,
) -> Result<String, Box<Response>> {
    let meter = db::get_meter(db, meter_id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| Box::new(not_found_fragment()))?;
    let instances = db::list_meter_instances(db, meter_id)
        .await
        .map_err(db_err)?;
    let rows = sort_instances(
        instances
            .iter()
            .map(views::InstanceRow::from_instance)
            .collect(),
    );
    render(InstancesSectionTemplate {
        v: views::InstancesSection {
            meter: MeterCard::from_meter(&meter),
            instances: rows,
            today: today(),
        },
    })
}

pub(crate) async fn render_readings(
    db: &sqlx::PgPool,
    meter_id: i64,
) -> Result<String, Box<Response>> {
    let meter = db::get_meter(db, meter_id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| Box::new(not_found_fragment()))?;
    let instances = db::list_meter_instances(db, meter_id)
        .await
        .map_err(db_err)?;
    let mut readings: Vec<views::ReadingRow> = Vec::new();
    for instance in &instances {
        for r in db::list_readings(db, instance.id).await.map_err(db_err)? {
            readings.push(views::ReadingRow {
                reading_date: views::fmt_date(r.reading_date),
                meter_number: instance.meter_number.clone(),
                value: views::fmt_decimal(r.value),
            });
        }
    }
    readings = views::sort_readings_newest_first(readings);
    render(ReadingsTemplate {
        v: ReadingsView {
            unit: meter.unit,
            readings,
        },
    })
}

fn render_reading_form_oob(meter_unit: &str, meter_instance_id: i64) -> String {
    // out-of-band swap fragment; rendering can't realistically fail, fall back to empty.
    ReadingFormTemplate {
        form: ReadingFormView {
            active_instance_id: meter_instance_id,
            unit: meter_unit.to_string(),
            today: today(),
            error: None,
            oob: true,
        },
    }
    .render()
    .unwrap_or_default()
}

fn db_err(e: sqlx::Error) -> Box<Response> {
    Box::new(
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html("<p class=\"form-error\">internal_server_error</p>".to_string()),
        )
            .into_response()
            .into_response_with_log(e),
    )
}

fn not_found_fragment() -> Response {
    (
        StatusCode::NOT_FOUND,
        Html("<p class=\"form-error\">not_found</p>".to_string()),
    )
        .into_response()
}

// small extension to log; keeps `?`-style readability
trait ResponseWithLog {
    fn into_response_with_log(self, e: sqlx::Error) -> Response;
}
impl ResponseWithLog for Response {
    fn into_response_with_log(self, e: sqlx::Error) -> Response {
        tracing::error!("Database error: {:?}", e);
        self
    }
}

// ---------------------------------------------------------------------------
// meters
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct CreateMeterForm {
    pub name: String,
    pub unit: String,
}

pub async fn create_meter(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CreateMeterForm>,
) -> Response {
    let hx = is_hx(&headers);
    let req = CreateMeter {
        name: form.name.trim().to_string(),
        unit: form.unit.trim().to_string(),
    };

    match db::create_meter(&state.db, &req).await {
        Ok(_meter) => {
            if !hx {
                return Redirect::to("/").into_response(); // PRG
            }
            match render_meters_list(&state.db).await {
                Ok(body) => ok_html(body, &toast("Meter created", "ok")),
                Err(resp) => *resp,
            }
        }
        Err(e) => {
            let msg = if sqlx_is_unique(&e) {
                "Meter already exists"
            } else {
                "Could not create meter"
            };
            if !hx {
                return Redirect::to("/").into_response();
            }
            match render_meters_list(&state.db).await {
                Ok(body) => ok_html(body, &toast(msg, "error")),
                Err(resp) => *resp,
            }
        }
    }
}

pub async fn delete_meter(State(state): State<AppState>, Path(meter_id): Path<i64>) -> Response {
    match db::delete_meter(&state.db, meter_id).await {
        Ok(true) => {
            // ask htmx to navigate home; also a normal redirect fallback.
            (StatusCode::OK, [(HX_REDIRECT, "/")], Html(String::new())).into_response()
        }
        Ok(false) => not_found_fragment(),
        Err(_e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html("<p class=\"form-error\">internal_server_error</p>".to_string()),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// meter instances
// ---------------------------------------------------------------------------

pub async fn create_meter_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(meter_id): Path<i64>,
    Form(req): Form<CreateMeterInstance>,
) -> Response {
    let hx = is_hx(&headers);

    if !db::meter_exists(&state.db, meter_id).await.unwrap_or(false) {
        return not_found_fragment();
    }

    let result = db::create_meter_instance(&state.db, meter_id, &req).await;

    if !hx {
        return match result {
            Ok(_) => Redirect::to(&format!("/meters/{meter_id}")).into_response(),
            Err(_) => Redirect::to(&format!("/meters/{meter_id}")).into_response(),
        };
    }

    match result {
        Ok(_instance) => match render_instances_section(&state.db, meter_id).await {
            Ok(section) => {
                let unit = db::get_meter(&state.db, meter_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.unit)
                    .unwrap_or_default();
                // OOB: refresh reading form targeting the (new) active instance.
                let oob = active_instance_oob(&state.db, meter_id, &unit).await;
                ok_html(
                    format!("{section}{oob}"),
                    &toast("Meter instance added", "ok"),
                )
            }
            Err(resp) => *resp,
        },
        Err(e) => {
            let msg = if sqlx_is_unique(&e) {
                "Meter number already used"
            } else {
                "Could not add meter instance"
            };
            match render_instances_section(&state.db, meter_id).await {
                Ok(section) => ok_html(section, &toast(msg, "error")),
                Err(resp) => *resp,
            }
        }
    }
}

async fn active_instance_oob(db: &sqlx::PgPool, meter_id: i64, unit: &str) -> String {
    match db::list_meter_instances(db, meter_id).await {
        Ok(instances) => instances
            .iter()
            .find(|i| i.removed_at.is_none())
            .map(|i| render_reading_form_oob(unit, i.id))
            .unwrap_or_default(),
        Err(_) => String::new(),
    }
}

#[derive(Deserialize)]
pub struct RemoveInstanceForm {
    pub removed_at: Option<chrono::NaiveDate>,
}

pub async fn remove_meter_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(meter_instance_id): Path<i64>,
    Form(form): Form<RemoveInstanceForm>,
) -> Response {
    let hx = is_hx(&headers);
    let removed_at = form
        .removed_at
        .unwrap_or_else(|| chrono::Local::now().date_naive());

    // find meter_id for re-render + PRG redirect
    let meter_id = match db::meter_instance_exists(&state.db, meter_instance_id).await {
        Ok(true) => find_meter_id(&state.db, meter_instance_id).await,
        _ => None,
    };

    let result = db::remove_meter_instance(&state.db, meter_instance_id, removed_at).await;

    let Some(meter_id) = meter_id.or(result
        .as_ref()
        .ok()
        .and_then(|i| i.as_ref())
        .map(|i| i.meter_id))
    else {
        return not_found_fragment();
    };

    if !hx {
        return Redirect::to(&format!("/meters/{meter_id}")).into_response();
    }

    match result {
        Ok(_instance) => match render_instances_section(&state.db, meter_id).await {
            Ok(section) => ok_html(section, &toast("Meter instance removed", "ok")),
            Err(resp) => *resp,
        },
        Err(e) => {
            let msg = if sqlx_is_unique(&e) {
                "conflict"
            } else {
                "Could not remove meter instance"
            };
            match render_instances_section(&state.db, meter_id).await {
                Ok(section) => ok_html(section, &toast(msg, "error")),
                Err(resp) => *resp,
            }
        }
    }
}

async fn find_meter_id(db: &sqlx::PgPool, meter_instance_id: i64) -> Option<i64> {
    sqlx::query_scalar::<_, i64>("SELECT meter_id FROM meter_instances WHERE id = $1")
        .bind(meter_instance_id)
        .fetch_optional(db)
        .await
        .ok()
        .flatten()
}

pub async fn exchange_meter_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(old_meter_instance_id): Path<i64>,
    Form(req): Form<ExchangeMeterInstance>,
) -> Response {
    let hx = is_hx(&headers);
    let meter_id = find_meter_id(&state.db, old_meter_instance_id).await;

    let result = db::exchange_meter_instance(&state.db, old_meter_instance_id, &req).await;

    let Some(meter_id) = meter_id else {
        return not_found_fragment();
    };

    if !hx {
        return Redirect::to(&format!("/meters/{meter_id}")).into_response();
    }

    match result {
        Ok(Some(_new)) => match render_instances_section(&state.db, meter_id).await {
            Ok(section) => {
                let unit = db::get_meter(&state.db, meter_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.unit)
                    .unwrap_or_default();
                let oob = active_instance_oob(&state.db, meter_id, &unit).await;
                ok_html(format!("{section}{oob}"), &toast("Meter exchanged", "ok"))
            }
            Err(resp) => *resp,
        },
        Ok(None) => not_found_fragment(),
        Err(e) => {
            let msg = if sqlx_is_unique(&e) {
                "Meter number already used"
            } else {
                "Could not exchange meter"
            };
            match render_instances_section(&state.db, meter_id).await {
                Ok(section) => ok_html(section, &toast(msg, "error")),
                Err(resp) => *resp,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// readings
// ---------------------------------------------------------------------------

pub async fn create_reading(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(meter_instance_id): Path<i64>,
    Form(req): Form<CreateReading>,
) -> Response {
    let hx = is_hx(&headers);

    if !db::meter_instance_exists(&state.db, meter_instance_id)
        .await
        .unwrap_or(false)
    {
        return not_found_fragment();
    }

    let meter_id = find_meter_id(&state.db, meter_instance_id).await;
    let result = db::create_reading(&state.db, meter_instance_id, &req).await;

    let Some(meter_id) = meter_id else {
        return not_found_fragment();
    };

    if !hx {
        return Redirect::to(&format!("/meters/{meter_id}")).into_response();
    }

    match result {
        Ok(_reading) => match render_readings(&state.db, meter_id).await {
            Ok(readings) => {
                let unit = db::get_meter(&state.db, meter_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.unit)
                    .unwrap_or_default();
                let oob = render_reading_form_oob(&unit, meter_instance_id);
                ok_html(format!("{readings}{oob}"), &toast("Reading added", "ok"))
            }
            Err(resp) => *resp,
        },
        Err(e) => {
            let msg = if sqlx_is_unique(&e) {
                "A reading already exists for that date"
            } else {
                "Could not add reading"
            };
            match render_readings(&state.db, meter_id).await {
                Ok(readings) => ok_html(readings, &toast(msg, "error")),
                Err(resp) => *resp,
            }
        }
    }
}
