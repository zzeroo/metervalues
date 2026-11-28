//! Server-rendered usage + SVG chart (Phase 5).
//!
//! Builds a view model from `crate::usage` (pure data) and renders an SVG
//! string server-side, replacing the client-side `createUsageChart` in
//! `static/app.js`. Same CSS classes; same semantics (see `src/usage.rs`).
//! `viewBox 0 0 800 300`, padding top20/right20/bottom40/left60, inner
//! 720x240, `maxValue = max(max,1)`, x spread, `<title>` per point, `{:.3}`.
//!
//! PHASE-5 cleanups vs current JS (documented, not silent): uses exact
//! `rust_decimal`; `today` from `chrono::Local`; drops negative-consumption
//! (same `consumption >= 0` filter); unused `previousDate` not carried over;
//! monthly renders ALL months (current JS); "Last 12 months" rolling window
//! `date >= today-12mo`.

use rust_decimal::Decimal;

use crate::usage::{self, MonthlyPoint, ReadingPoint, UsageEntry};

pub const CHART_WIDTH: u32 = 800;
pub const CHART_HEIGHT: u32 = 300;
pub const PAD_TOP: u32 = 20;
pub const PAD_RIGHT: u32 = 20;
pub const PAD_BOTTOM: u32 = 40;
pub const PAD_LEFT: u32 = 60;
pub const INNER_W: u32 = CHART_WIDTH - PAD_LEFT - PAD_RIGHT;
pub const INNER_H: u32 = CHART_HEIGHT - PAD_TOP - PAD_BOTTOM;

#[derive(Debug, Clone)]
pub struct ChartPoint {
    pub month: String,
    pub value: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct UsageChart {
    pub width: u32,
    pub height: u32,
    pub pad_left: u32,
    pub pad_top: u32,
    pub inner_w: u32,
    pub inner_h: u32,
    pub axis_y: f64,
    pub path_d: String,
    pub points: Vec<ChartPoint>,
}

#[derive(Debug, Clone)]
pub struct UsageView {
    pub meter_id: i64,
    pub meter_name: String,
    pub unit: String,
    pub has_usage: bool,
    /// "Last usage"
    pub latest_value: Option<String>,
    /// "Last 12 months"
    pub last_12_months: String,
    pub chart: Option<UsageChart>,
    /// all monthly buckets (ascending), exposed for tables/tests
    pub monthly: Vec<MonthlyPoint>,
}

fn fmt3(d: Decimal) -> String {
    format!("{d:.3}")
}

/// Build chart geometry from monthly points (mirrors current JS math).
pub fn chart_from_monthly(monthly: &[MonthlyPoint], unit: &str) -> Option<UsageChart> {
    if monthly.is_empty() {
        return None;
    }

    let max_value = monthly
        .iter()
        .map(|p| p.value)
        .max()
        .unwrap_or(Decimal::ZERO)
        .max(Decimal::ONE); // max(..., 1)

    let n = monthly.len();
    let span = (n - 1).max(1) as f64;
    let max_f = max_value.to_string().parse::<f64>().unwrap_or(1.0);
    let max_f = if max_f <= 0.0 { 1.0 } else { max_f };

    let mut points = Vec::with_capacity(n);
    for (index, p) in monthly.iter().enumerate() {
        let x = PAD_LEFT as f64 + (index as f64 / span) * INNER_W as f64;
        let v = p.value.to_string().parse::<f64>().unwrap_or(0.0);
        let y = PAD_TOP as f64 + INNER_H as f64 - (v / max_f) * INNER_H as f64;
        points.push(ChartPoint {
            month: p.month.clone(),
            value: fmt3(p.value),
            x,
            y,
        });
    }

    let _ = unit; // unit is rendered in <title> by the template

    let path_d = points
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{} {:.3} {:.3}", if i == 0 { "M" } else { "L" }, p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ");

    Some(UsageChart {
        width: CHART_WIDTH,
        height: CHART_HEIGHT,
        pad_left: PAD_LEFT,
        pad_top: PAD_TOP,
        inner_w: INNER_W,
        inner_h: INNER_H,
        axis_y: (PAD_TOP + INNER_H) as f64,
        path_d,
        points,
    })
}

/// Assemble a `UsageView` from per-instance inputs.
/// `instances`: (initial_reading, readings) per physical instance.
pub fn usage_view(
    meter_id: i64,
    meter_name: &str,
    unit: &str,
    today: chrono::NaiveDate,
    instances: &[(Decimal, Vec<ReadingPoint>)],
) -> UsageView {
    let mut parts: Vec<UsageEntry> = Vec::new();
    for (initial, readings) in instances {
        parts.extend(usage::instance_usage(*initial, readings));
    }
    let entries = usage::combine(parts);

    let monthly = usage::monthly(&entries);
    let latest = usage::latest(&entries);
    let last_12_months = usage::rolling_total_12_months(&entries, today);

    UsageView {
        meter_id,
        meter_name: meter_name.to_string(),
        unit: unit.to_string(),
        has_usage: !entries.is_empty(),
        latest_value: latest.map(|e| fmt3(e.value)),
        last_12_months: fmt3(last_12_months),
        chart: chart_from_monthly(&monthly, unit),
        monthly,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn empty_is_not_enough_readings() {
        let v = usage_view(1, "M", "kWh", d("2026-11-28"), &[]);
        assert!(!v.has_usage);
        assert!(v.chart.is_none());
        assert!(v.latest_value.is_none());
        assert_eq!(v.last_12_months, "0.000");
    }

    #[test]
    fn chart_math_and_three_decimals() {
        let instances = vec![(
            Decimal::new(1000, 0),
            vec![
                ReadingPoint {
                    date: d("2026-01-31"),
                    value: Decimal::new(1100, 0),
                },
                ReadingPoint {
                    date: d("2026-02-28"),
                    value: Decimal::new(1250, 0),
                },
            ],
        )];
        let v = usage_view(1, "M", "kWh", d("2026-11-28"), &instances);
        assert!(v.has_usage);
        let chart = v.chart.unwrap();
        assert_eq!(chart.width, 800);
        assert_eq!(chart.inner_w, 720);
        // two monthly points; x spans full inner width
        assert!((chart.points[0].x - 60.0).abs() < 1e-6);
        assert!((chart.points[1].x - 780.0).abs() < 1e-6);
        assert!(chart.path_d.starts_with("M "));
        assert!(chart.path_d.contains(" L "));
        // latest + rolling are 3dp strings
        assert_eq!(v.latest_value.as_deref(), Some("150.000"));
    }

    #[test]
    fn max_value_at_least_one() {
        // tiny usage shouldn't blow up y; max clamped to 1
        let instances = vec![(
            Decimal::ZERO,
            vec![ReadingPoint {
                date: d("2026-01-01"),
                value: Decimal::new(1, 3),
            }], // 0.001
        )];
        let v = usage_view(1, "M", "kWh", d("2026-11-28"), &instances);
        let chart = v.chart.unwrap();
        // value 0.001 / max(=1) * inner_h -> y ~= top + inner_h - ~0
        assert!(chart.points[0].y <= PAD_TOP as f64 + INNER_H as f64);
        assert!(chart.points[0].y > PAD_TOP as f64);
    }
}
