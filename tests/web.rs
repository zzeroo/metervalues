mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header::CONTENT_TYPE},
};
use common::{cleanup_meter, test_db};
use rust_decimal::Decimal;
use tower::ServiceExt;

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

async fn body_string(response: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn dashboard_renders_html_meter_list() {
    let db = test_db().await;

    let meter_id: i64 =
        sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
            .bind("SSR Dashboard Test")
            .bind("kWh")
            .fetch_one(&db)
            .await
            .unwrap();

    let app = metervalues::create_app(db.clone());

    let response = app.oneshot(get("/")).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        content_type.starts_with("text/html"),
        "content-type was {content_type}"
    );

    let body = body_string(response).await;
    assert!(body.contains("<!DOCTYPE html>"));
    assert!(body.contains("id=\"meters-list\""));
    assert!(body.contains("SSR Dashboard Test"));
    assert!(body.contains(&format!("href=\"/meters/{meter_id}\"")));
    assert!(body.contains("/htmx.min.js"));
    assert!(body.contains("hx-boost=\"true\""));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn dashboard_renders_two_usage_charts_per_meter() {
    let db = test_db().await;

    let meter_id: i64 =
        sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
            .bind("SSR Charts Test")
            .bind("kWh")
            .fetch_one(&db)
            .await
            .unwrap();

    let instance_id: i64 = sqlx::query_scalar(
        r#"INSERT INTO meter_instances
           (meter_id, meter_number, initial_reading, initial_reading_date, installed_at)
           VALUES ($1,$2,0.000,'2024-01-01','2024-01-01') RETURNING id"#,
    )
    .bind(meter_id)
    .bind(format!("SSR-CHARTS-{meter_id}"))
    .fetch_one(&db)
    .await
    .unwrap();

    // One reading on the first of each month; consecutive values differ by 10,
    // so each full month of proration produces exactly 10 kWh.
    for (index, (year, month)) in (2024..=2026)
        .flat_map(|y| (1..=12).map(move |m| (y, m)))
        .enumerate()
    {
        let date = chrono::NaiveDate::from_ymd_opt(year, month, 1).unwrap();
        let value = Decimal::new(index as i64 * 10, 0);
        sqlx::query(
            "INSERT INTO readings (meter_instance_id, reading_date, value) VALUES ($1, $2, $3)",
        )
        .bind(instance_id)
        .bind(date)
        .bind(value)
        .execute(&db)
        .await
        .unwrap();
    }

    let app = metervalues::create_app(db.clone());
    let response = app.oneshot(get("/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;

    // Isolate this meter's section so parallel tests cannot interfere.
    let start = body
        .find(&format!("id=\"usage-{meter_id}\""))
        .expect("usage section missing");
    let section = &body[start..];
    let section = &section[..section.find("</section>").unwrap()];

    // Two charts, both rendered as server-side SVG.
    // Each title appears twice: once as the accessible SVG <title>, once as
    // the visible <text> heading.
    assert_eq!(
        section
            .matches("Monthly consumption calculated from cumulative meter readings.")
            .count(),
        2
    );
    assert_eq!(section.matches("Estimated annual consumption.").count(), 2);
    assert!(section.contains("class=\"usage-line\""));
    assert!(section.contains("class=\"usage-bar\""));
    assert!(section.contains("class=\"chart-grid\""));
    assert!(section.contains(">Jan</text>"));
    assert!(section.contains(">Dec</text>"));
    assert!(section.contains(">2024</text>"));
    assert!(section.contains(">2026</text>"));
    assert!(section.contains("kWh"));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn meter_detail_renders_readonly_sections() {
    let db = test_db().await;

    let meter_id: i64 =
        sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
            .bind("SSR Detail Test")
            .bind("m³")
            .fetch_one(&db)
            .await
            .unwrap();

    // one removed (old) + one active (new) instance; installed dates chosen
    // so "active first" ordering can be asserted.
    sqlx::query(
        r#"INSERT INTO meter_instances
           (meter_id, meter_number, initial_reading, initial_reading_date, installed_at, removed_at)
           VALUES ($1,'SSR-OLD',1000.000,'2026-01-01','2026-01-01','2026-06-01')"#,
    )
    .bind(meter_id)
    .execute(&db)
    .await
    .unwrap();

    let new_instance_id: i64 = sqlx::query_scalar(
        r#"INSERT INTO meter_instances
           (meter_id, meter_number, initial_reading, initial_reading_date, installed_at)
           VALUES ($1,'SSR-NEW',0.000,'2026-06-02','2026-06-02') RETURNING id"#,
    )
    .bind(meter_id)
    .fetch_one(&db)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO readings (meter_instance_id, reading_date, value) VALUES ($1, $2, $3)",
    )
    .bind(new_instance_id)
    .bind(chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap())
    .bind(Decimal::new(50_000, 3))
    .execute(&db)
    .await
    .unwrap();

    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(get(&format!("/meters/{meter_id}")))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;

    assert!(body.contains("SSR Detail Test"));
    assert!(body.contains("id=\"instances-grid\""));
    assert!(body.contains("id=\"readings-table\""));

    // active instance first
    let active_pos = body.find("SSR-NEW").expect("active instance present");
    let removed_pos = body.find("SSR-OLD").expect("removed instance present");
    assert!(
        active_pos < removed_pos,
        "active instance should sort first"
    );
    assert!(body.contains("Status: Active"));
    assert!(body.contains("Removed: 2026-06-01"));

    // readings table newest-first, with meter number + unit
    assert!(body.contains("<td>2026-07-01</td>"));
    assert!(body.contains("50.000 m³"));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn meter_detail_escapes_user_input() {
    let db = test_db().await;

    let meter_id: i64 =
        sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
            .bind("<script>alert('x')</script>")
            .bind("kWh")
            .fetch_one(&db)
            .await
            .unwrap();

    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(get(&format!("/meters/{meter_id}")))
        .await
        .unwrap();
    let body = body_string(response).await;

    assert!(
        !body.contains("<script>alert('x')</script>"),
        "unescaped output!"
    );
    assert!(body.contains("&#60;script&#62;") || body.contains("&lt;script&gt;"));

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn meter_detail_not_found() {
    let db = test_db().await;
    let app = metervalues::create_app(db);

    let response = app.oneshot(get("/meters/999999999")).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn old_json_api_still_works() {
    let db = test_db().await;
    let app = metervalues::create_app(db);

    let response = app.oneshot(get("/api/meters")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(content_type.starts_with("application/json"));
}

// ---- Phase 6: legacy vanilla removed; /meter.html -> /meters/{id} 301 ----

#[tokio::test]
async fn legacy_meter_html_redirects_301() {
    let db = test_db().await;
    let meter_id = make_meter_phase6(&db).await;
    let app = metervalues::create_app(db.clone());

    let response = app
        .oneshot(get(&format!("/meter.html?id={meter_id}")))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        format!("/meters/{meter_id}")
    );

    cleanup_meter(&db, meter_id).await;
}

#[tokio::test]
async fn legacy_meter_html_without_id_redirects_home() {
    let db = test_db().await;
    let app = metervalues::create_app(db);

    let response = app.oneshot(get("/meter.html")).await.unwrap();
    assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/"
    );
}

#[tokio::test]
async fn vanilla_assets_removed() {
    let db = test_db().await;
    let app = metervalues::create_app(db);

    for uri in ["/app.js", "/meter.js", "/index.html", "/meter.html.js"] {
        let response = app.clone().oneshot(get(uri)).await.unwrap();
        assert!(
            !response.status().is_success(),
            "{uri} should not be served"
        );
    }
}

async fn make_meter_phase6(db: &sqlx::PgPool) -> i64 {
    sqlx::query_scalar("INSERT INTO meters (name, unit) VALUES ($1, $2) RETURNING id")
        .bind("Phase6 Redirect")
        .bind("kWh")
        .fetch_one(db)
        .await
        .unwrap()
}
