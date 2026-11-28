mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header::CONTENT_TYPE},
};
use common::{cleanup_meter, test_db};
use tower::ServiceExt;

const HX_REQUEST: &str = "HX-Request";
const HX_TRIGGER: &str = "HX-Trigger";
const HX_REDIRECT: &str = "HX-Redirect";
const FORM: &str = "application/x-www-form-urlencoded";

fn req(method: Method, uri: &str, body: &str, hx: bool) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, FORM);
    if hx {
        b = b.header(HX_REQUEST, "true");
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn body_string(response: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn make_meter(db: &sqlx::PgPool, name: &str) -> i64 {
    sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind("kWh")
        .fetch_one(db)
        .await
        .unwrap()
}

#[tokio::test]
async fn ui_create_meter_returns_fragment_and_toast() {
    let db = test_db().await;
    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(req(
            Method::POST,
            "/ui/meters",
            "name=UI+Test+Meter&unit=kWh",
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let trigger = response
        .headers()
        .get(HX_TRIGGER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(trigger.contains("showToast"), "{trigger}");

    let body = body_string(response).await;
    assert!(body.contains("id=\"meters-list\""));
    assert!(body.contains("UI Test Meter"));
    assert!(!body.contains("<!DOCTYPE html>"), "fragment, not full page");

    // created in DB
    let id: i64 = sqlx::query_scalar("SELECT id FROM meters WHERE name='UI Test Meter'")
        .fetch_one(&db)
        .await
        .unwrap();
    cleanup_meter(&db, id).await;
}

#[tokio::test]
async fn ui_create_meter_no_js_uses_prg_redirect() {
    let db = test_db().await;
    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(req(
            Method::POST,
            "/ui/meters",
            "name=PRG+Meter&unit=kWh",
            false,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER); // Post/Redirect/Get
    assert_eq!(
        response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/"
    );

    let id: i64 = sqlx::query_scalar("SELECT id FROM meters WHERE name='PRG Meter'")
        .fetch_one(&db)
        .await
        .unwrap();
    cleanup_meter(&db, id).await;
}

#[tokio::test]
async fn ui_delete_meter_hx_redirect_home() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Delete Test").await;
    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(req(
            Method::DELETE,
            &format!("/ui/meters/{meter_id}"),
            "",
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(HX_REDIRECT)
            .unwrap()
            .to_str()
            .unwrap(),
        "/"
    );

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM meters WHERE id=$1)")
        .bind(meter_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!exists);
}

#[tokio::test]
async fn ui_create_meter_instance_returns_section() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Instance Test").await;
    let app = metervalues::create_app(db.clone());

    let body = "meter_number=UI-INST-1&initial_reading=1000.000&initial_reading_date=2026-01-01&installed_at=2026-01-01";
    let response = app
        .oneshot(req(
            Method::POST,
            &format!("/ui/meters/{meter_id}/instances"),
            body,
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let s = body_string(response).await;
    assert!(s.contains("id=\"meter-instances-section\""));
    assert!(s.contains("UI-INST-1"));
    assert!(s.contains("Status: Active"));
    // OOB reading-form refresh for the new active instance
    assert!(s.contains("hx-swap-oob=\"true\""));
    assert!(s.contains("id=\"reading-form\""));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn ui_create_duplicate_instance_conflict_keeps_state() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Dup Instance").await;
    sqlx::query(
        "INSERT INTO meter_instances(meter_id,meter_number,initial_reading,initial_reading_date,installed_at) VALUES($1,'DUP-NUM',0.000,'2026-01-01','2026-01-01')",
    )
    .bind(meter_id).execute(&db).await.unwrap();
    // second meter to try reusing the same meter_number
    let other = make_meter(&db, "UI Dup Other").await;

    let app = metervalues::create_app(db.clone());
    let body = "meter_number=DUP-NUM&initial_reading=0.000&initial_reading_date=2026-01-01&installed_at=2026-01-01";
    let response = app
        .oneshot(req(
            Method::POST,
            &format!("/ui/meters/{other}/instances"),
            body,
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK); // htmx swaps only 2xx
    let trigger = response
        .headers()
        .get(HX_TRIGGER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(trigger.contains("error"), "{trigger}");

    // nothing created on `other`
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meter_instances WHERE meter_id=$1")
        .bind(other)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);

    cleanup_meter(&db, meter_id).await;
    cleanup_meter(&db, other).await;
}

#[tokio::test]
async fn ui_add_reading_returns_readings_and_resets_form() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Reading Test").await;
    let inst: i64 = sqlx::query_scalar(
        "INSERT INTO meter_instances(meter_id,meter_number,initial_reading,initial_reading_date,installed_at) VALUES($1,'UI-READ-1',1000.000,'2026-01-01','2026-01-01') RETURNING id",
    ).bind(meter_id).fetch_one(&db).await.unwrap();

    let app = metervalues::create_app(db.clone());
    let response = app
        .clone()
        .oneshot(req(
            Method::POST,
            &format!("/ui/meter-instances/{inst}/readings"),
            "reading_date=2026-02-01&value=1100.000",
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let s = body_string(response).await;
    assert!(s.contains("id=\"readings\""));
    assert!(s.contains("1100.000 kWh"));
    assert!(s.contains("hx-swap-oob=\"true\"")); // OOB reading-form reset
    // duplicate date -> error toast, no duplicate row
    let dup = app
        .oneshot(req(
            Method::POST,
            &format!("/ui/meter-instances/{inst}/readings"),
            "reading_date=2026-02-01&value=1200.000",
            true,
        ))
        .await
        .unwrap();
    let trig = dup
        .headers()
        .get(HX_TRIGGER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(trig.contains("error"), "{trig}");
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM readings WHERE meter_instance_id=$1 AND reading_date='2026-02-01'",
    )
    .bind(inst)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn ui_remove_and_exchange_instance() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Remove Exchange").await;
    let inst: i64 = sqlx::query_scalar(
        "INSERT INTO meter_instances(meter_id,meter_number,initial_reading,initial_reading_date,installed_at) VALUES($1,'UI-RE-OLD',1000.000,'2026-01-01','2026-01-01') RETURNING id",
    ).bind(meter_id).fetch_one(&db).await.unwrap();

    let app = metervalues::create_app(db.clone());

    // exchange
    let body = "removed_at=2026-06-01&meter_number=UI-RE-NEW&initial_reading=0.000&initial_reading_date=2026-06-01&installed_at=2026-06-01";
    let resp = app
        .clone()
        .oneshot(req(
            Method::POST,
            &format!("/ui/meter-instances/{inst}/exchange"),
            body,
            true,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let s = body_string(resp).await;
    assert!(s.contains("UI-RE-NEW"));
    let active_old: Option<chrono::NaiveDate> =
        sqlx::query_scalar("SELECT removed_at FROM meter_instances WHERE id=$1")
            .bind(inst)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(active_old, chrono::NaiveDate::from_ymd_opt(2026, 6, 1));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn ui_remove_meter_instance_patch() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI Patch Remove").await;
    let inst: i64 = sqlx::query_scalar(
        "INSERT INTO meter_instances(meter_id,meter_number,initial_reading,initial_reading_date,installed_at) VALUES($1,'UI-PATCH-1',0.000,'2026-01-01','2026-01-01') RETURNING id",
    ).bind(meter_id).fetch_one(&db).await.unwrap();

    let app = metervalues::create_app(db.clone());
    let response = app
        .oneshot(req(
            Method::PATCH,
            &format!("/ui/meter-instances/{inst}"),
            "removed_at=2026-06-01",
            true,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let trig = response
        .headers()
        .get(HX_TRIGGER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(trig.contains("showToast"), "{trig}");

    let removed: Option<chrono::NaiveDate> =
        sqlx::query_scalar("SELECT removed_at FROM meter_instances WHERE id=$1")
            .bind(inst)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(removed, chrono::NaiveDate::from_ymd_opt(2026, 6, 1));

    cleanup_meter(&db, meter_id).await;
}
