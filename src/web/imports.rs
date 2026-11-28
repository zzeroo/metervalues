//! CSV import over htmx + multipart (`/ui/import/*`) — Phase 4.
//!
//! Reuses `crate::import::{import_meters, import_meter_instances,
//! import_readings}` UNCHANGED (all-or-nothing transactions, header mapping,
//! references by meter name / meter number). Only the HTTP shell differs from
//! `crate::api::import` (`/api/import/*`, raw CSV body, 201/400):
//!
//! * multipart form `hx-encoding="multipart/form-data"`, file field `name="file"`;
//! * optional `meter_id` field to re-render the current meter page fragment;
//! * `hx-target` fragment re-render + `HX-Trigger` toast;
//! * no-JS fallback: Post/Redirect/Get when `HX-Request` is absent.
//!
//! CSV contents are NOT trusted; a malformed row / unknown reference / DB
//! violation rolls back the whole import (db layer), re-renders current
//! state unchanged + error toast. Raw `/api/import/*` is unaffected.
//!
//! Cross-meter note: CSV `meter_name`/`meter_number` can reference meters
//! other than the current page; we re-render the KNOWN current target. For a
//! guaranteed full refresh a caller can use `HX-Refresh` instead.
//!
//! htmx swaps only 2xx -> recoverable import failures return 200.

use axum::{
    extract::{Multipart, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
};

use crate::{
    import,
    state::AppState,
    web::ui::{
        is_hx, ok_html, render_instances_section, render_meters_list, render_readings, toast,
    },
};

fn bad_request_fragment(msg: &str) -> Response {
    // recoverable -> 200 so htmx swaps; see note
    (
        StatusCode::OK,
        Html(format!("<p class=\"form-error\">{msg}</p>")),
    )
        .into_response()
}

/// Pull `file` (CSV bytes) + optional `meter_id` out of a multipart form.
async fn read_multipart(mut multipart: Multipart) -> Result<(Vec<u8>, Option<i64>), Box<Response>> {
    let mut csv: Option<Vec<u8>> = None;
    let mut meter_id: Option<i64> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| Box::new(bad_request_fragment("invalid multipart body")))?
    {
        match field.name().unwrap_or("") {
            "file" => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| Box::new(bad_request_fragment("could not read uploaded file")))?;
                csv = Some(bytes.to_vec());
            }
            "meter_id" => {
                if let Ok(text) = field.text().await {
                    meter_id = text.trim().parse::<i64>().ok();
                }
            }
            _ => {} // ignore unknown fields
        }
    }

    match csv {
        Some(csv) => Ok((csv, meter_id)),
        None => Err(Box::new(bad_request_fragment(
            "no file field named \"file\"",
        ))),
    }
}

async fn re_render_instances(db: &sqlx::PgPool, meter_id: Option<i64>) -> Option<String> {
    match meter_id {
        Some(id) => render_instances_section(db, id).await.ok(),
        None => None,
    }
}

async fn re_render_readings(db: &sqlx::PgPool, meter_id: Option<i64>) -> Option<String> {
    match meter_id {
        Some(id) => render_readings(db, id).await.ok(),
        None => None,
    }
}

fn prg(location: &str) -> Response {
    Redirect::to(location).into_response()
}

// ---------------------------------------------------------------------------
// POST /ui/import/meters
// ---------------------------------------------------------------------------

pub async fn import_meters(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    let hx = is_hx(&headers);

    let (csv, _meter_id) = match read_multipart(multipart).await {
        Ok(v) => v,
        Err(resp) => return *resp,
    };

    // NOTE: `import::*` returns `Box<dyn Error>` (not `Send`); consume it
    // with `.is_ok()` so nothing non-Send is held across `.await`.
    let imported = import::import_meters(&state.db, &csv).await.is_ok();

    if !hx {
        return prg("/");
    }

    let msg = if imported {
        "Meters imported"
    } else {
        "Could not import meters"
    };
    let kind = if imported { "ok" } else { "error" };
    match render_meters_list(&state.db).await {
        Ok(list) => ok_html(list, &toast(msg, kind)),
        Err(resp) => *resp,
    }
}

// ---------------------------------------------------------------------------
// POST /ui/import/meter-instances
// ---------------------------------------------------------------------------

pub async fn import_meter_instances(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    let hx = is_hx(&headers);

    let (csv, meter_id) = match read_multipart(multipart).await {
        Ok(v) => v,
        Err(resp) => return *resp,
    };

    let imported = import::import_meter_instances(&state.db, &csv)
        .await
        .is_ok();

    if !hx {
        return prg(meter_id
            .map(|id| format!("/meters/{id}"))
            .as_deref()
            .unwrap_or("/"));
    }

    let msg = if imported {
        "Meter instances imported"
    } else {
        "Could not import meter instances"
    };
    let kind = if imported { "ok" } else { "error" };
    match re_render_instances(&state.db, meter_id).await {
        Some(section) => ok_html(section, &toast(msg, kind)),
        None => ok_html(String::new(), &toast(msg, kind)),
    }
}

// ---------------------------------------------------------------------------
// POST /ui/import/readings
// ---------------------------------------------------------------------------

pub async fn import_readings(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    let hx = is_hx(&headers);

    let (csv, meter_id) = match read_multipart(multipart).await {
        Ok(v) => v,
        Err(resp) => return *resp,
    };

    let imported = import::import_readings(&state.db, &csv).await.is_ok();

    if !hx {
        return prg(meter_id
            .map(|id| format!("/meters/{id}"))
            .as_deref()
            .unwrap_or("/"));
    }

    let msg = if imported {
        "Readings imported"
    } else {
        "Could not import readings"
    };
    let kind = if imported { "ok" } else { "error" };
    match re_render_readings(&state.db, meter_id).await {
        Some(readings) => ok_html(readings, &toast(msg, kind)),
        None => ok_html(String::new(), &toast(msg, kind)),
    }
}
