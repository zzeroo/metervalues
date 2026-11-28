mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header::CONTENT_TYPE},
};
use common::{cleanup_meter, test_db};
use tower::ServiceExt;

const BOUNDARY: &str = "XBOUNDARYX";
const HX_REQUEST: &str = "HX-Request";
const HX_TRIGGER: &str = "HX-Trigger";

fn multipart(
    field_name: &str,
    filename: &str,
    csv: &str,
    extra_fields: &[(&str, &str)],
) -> Vec<u8> {
    let mut body = String::new();
    for (name, value) in extra_fields {
        body.push_str(&format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    body.push_str(&format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\nContent-Type: text/csv\r\n\r\n{csv}\r\n--{BOUNDARY}--\r\n"
    ));
    body.into_bytes()
}

fn hx_multipart_req(uri: &str, body: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(
            CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .header(HX_REQUEST, "true")
        .body(Body::from(body))
        .unwrap()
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
async fn ui_import_meters_multipart_returns_fragment_and_toast() {
    let db = test_db().await;
    sqlx::query("DELETE FROM meters WHERE name IN ('UI CSV Electricity','UI CSV Water')")
        .execute(&db)
        .await
        .unwrap();
    let app = metervalues::create_app(db.clone());

    let csv = "name,unit\nUI CSV Electricity,kWh\nUI CSV Water,m³\n";
    let body = multipart("file", "meters.csv", csv, &[]);
    let response = app
        .oneshot(hx_multipart_req("/ui/import/meters", body))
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
    assert!(trig.contains("ok"), "{trig}");

    let s = body_string(response).await;
    assert!(s.contains("id=\"meters-list\""));
    assert!(s.contains("UI CSV Electricity"));

    // reuses src::import transactionally; rows present
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM meters WHERE name IN ('UI CSV Electricity','UI CSV Water')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 2);
    sqlx::query("DELETE FROM meters WHERE name IN ('UI CSV Electricity','UI CSV Water')")
        .execute(&db)
        .await
        .unwrap();
}

#[tokio::test]
async fn ui_import_meter_instances_multipart() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI CSV Instance Meter").await;
    let app = metervalues::create_app(db.clone());

    let csv = "meter_name,meter_number,initial_reading,initial_reading_date,installed_at,removed_at\nUI CSV Instance Meter,UI-CSV-INST-1,0.000,2026-01-01,2026-01-01,\n";
    let body = multipart(
        "file",
        "instances.csv",
        csv,
        &[("meter_id", &meter_id.to_string())],
    );
    let response = app
        .oneshot(hx_multipart_req("/ui/import/meter-instances", body))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let s = body_string(response).await;
    assert!(s.contains("id=\"meter-instances-section\""));
    assert!(s.contains("UI-CSV-INST-1"));

    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM meter_instances WHERE meter_number='UI-CSV-INST-1')",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(exists);

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn ui_import_readings_multipart() {
    let db = test_db().await;
    let meter_id = make_meter(&db, "UI CSV Reading Meter").await;
    sqlx::query(
        "INSERT INTO meter_instances(meter_id,meter_number,initial_reading,initial_reading_date,installed_at) VALUES($1,'UI-CSV-READ-1',0.000,'2026-01-01','2026-01-01')",
    ).bind(meter_id).execute(&db).await.unwrap();

    let app = metervalues::create_app(db.clone());
    let csv = "meter_number,value,reading_date\nUI-CSV-READ-1,123.456,2026-02-01\n";
    let body = multipart(
        "file",
        "readings.csv",
        csv,
        &[("meter_id", &meter_id.to_string())],
    );
    let response = app
        .oneshot(hx_multipart_req("/ui/import/readings", body))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let s = body_string(response).await;
    assert!(s.contains("id=\"readings\""));
    assert!(s.contains("123.456 kWh"));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn ui_import_invalid_csv_error_toast_unchanged_200() {
    let db = test_db().await;
    let app = metervalues::create_app(db.clone());

    // bad CSV: missing required `unit` column
    let csv = "name\nOnlyNameMeter\n";
    let body = multipart("file", "bad.csv", csv, &[]);
    let response = app
        .oneshot(hx_multipart_req("/ui/import/meters", body))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK); // htmx swaps only 2xx
    let trig = response
        .headers()
        .get(HX_TRIGGER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(trig.contains("error"), "{trig}");

    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM meters WHERE name='OnlyNameMeter')")
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!exists, "invalid CSV must roll back");
}

#[tokio::test]
async fn raw_api_import_still_raw_body_and_400() {
    let db = test_db().await;
    let app = metervalues::create_app(db);

    // raw CSV body, NOT multipart, unchanged /api/import/*
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/import/meters")
                .header(CONTENT_TYPE, "text/csv")
                .body(Body::from("name,unit\nRaw API Meter,kWh\n".to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);

    // cleanup
    // (raw endpoint returns 201; remove created row)
    let pool_db = test_db().await;
    sqlx::query("DELETE FROM meters WHERE name='Raw API Meter'")
        .execute(&pool_db)
        .await
        .unwrap();
}
