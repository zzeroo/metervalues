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
pub fn chart_from_monthly(monthly: &[MonthlyPoint]) -> Option<UsageChart> {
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
        chart: chart_from_monthly(&monthly),
        monthly,
    }
}

// ---------------------------------------------------------------------------
// Phase-8 revision: TWO server-rendered SVG charts per meter (no JS/Chart.js)
// + per-year coloring: LIGHT for past years, STRONG RED for current year.
// Calculation = prorated daily (`usage::prorated_monthly`); my reading-date
// `usage_view` summary above is left intact.
// ---------------------------------------------------------------------------

pub const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const CURRENT_YEAR_COLOR: &str = "#d32f2f"; // strong red (current year)
// past years: bold blue (year before) -> progressively lighter -> nearly gray (oldest)
pub const PAST_BOLD_BLUE: (u8, u8, u8) = (0x1f, 0x6f, 0xeb);
pub const PAST_NEARLY_GRAY: (u8, u8, u8) = (0xc8, 0xc8, 0xc8);

fn lerp(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 + (b as f64 - a as f64) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// `year >= current_year` -> strong red; otherwise a blue->gray gradient.
/// `distance = current_year - year`; `t = (distance-1)/(max_distance-1)`,
/// where `max_distance = current_year - oldest_year`. t=0 (year before) ->
/// bold blue; t=1 (oldest) -> nearly gray. Returns `#rrggbb`.
pub fn year_color(year: i32, current_year: i32, oldest_year: i32) -> String {
    if year >= current_year {
        return CURRENT_YEAR_COLOR.to_string();
    }

    let max_distance = (current_year - oldest_year).max(1);
    let distance = current_year - year;
    let t = if max_distance <= 1 {
        0.0
    } else {
        (distance - 1) as f64 / (max_distance - 1) as f64
    };

    let (r, g, b) = (
        lerp(PAST_BOLD_BLUE.0, PAST_NEARLY_GRAY.0, t),
        lerp(PAST_BOLD_BLUE.1, PAST_NEARLY_GRAY.1, t),
        lerp(PAST_BOLD_BLUE.2, PAST_NEARLY_GRAY.2, t),
    );

    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Debug, Clone)]
pub struct SeriesPoint {
    pub x: f64,
    pub y: f64,
    pub month: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct YearSeries {
    pub year: i32,
    pub color: String,
    pub points: Vec<SeriesPoint>,
    pub polyline: String,
    pub legend_y: u32,
}

#[derive(Debug, Clone)]
pub struct MonthlyComparison {
    pub width: u32,
    pub height: u32,
    pub pad_left: u32,
    pub pad_top: u32,
    pub inner_w: u32,
    pub inner_h: u32,
    pub axis_y: f64,
    pub months: Vec<String>,
    pub series: Vec<YearSeries>,
    pub current_year: i32,
}

#[derive(Debug, Clone)]
pub struct AnnualBar {
    pub year: i32,
    pub value: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub color: String,
}

#[derive(Debug, Clone)]
pub struct AnnualChart {
    pub width: u32,
    pub height: u32,
    pub pad_left: u32,
    pub pad_top: u32,
    pub inner_w: u32,
    pub inner_h: u32,
    pub axis_y: f64,
    pub bars: Vec<AnnualBar>,
    pub current_year: i32,
}

#[derive(Debug, Clone)]
pub struct MeterCharts {
    pub meter_id: i64,
    pub meter_name: String,
    pub unit: String,
    pub monthly: Option<MonthlyComparison>,
    pub annual: Option<AnnualChart>,
    /// year-to-date cards (Jan -> current month), prorated; left=last year, right=current
    pub ytd_last: Option<YtdCard>,
    pub ytd_current: Option<YtdCard>,
}

#[derive(Debug, Clone)]
pub struct YtdCard {
    pub label: String,
    pub value: String,
}

/// Build two charts per meter from per-instance readings (prorated daily).
pub fn meter_charts(
    meter_id: i64,
    meter_name: &str,
    unit: &str,
    current_year: i32,
    current_month: u32,
    instances: &[(Decimal, Vec<ReadingPoint>)],
) -> MeterCharts {
    let monthly_points = usage::prorated_monthly(instances); // sorted YYYY-MM
    MeterCharts {
        meter_id,
        meter_name: meter_name.to_string(),
        unit: unit.to_string(),
        monthly: monthly_comparison(&monthly_points, current_year),
        annual: annual_chart(&monthly_points, current_year),
        ytd_last: ytd_card(&monthly_points, current_year - 1, current_month),
        ytd_current: ytd_card(&monthly_points, current_year, current_month),
    }
}

fn ytd_card(monthly: &[MonthlyPoint], year: i32, upto_month: u32) -> Option<YtdCard> {
    let mut total = Decimal::ZERO;
    let mut found = false;
    for p in monthly {
        let Some((y, m)) = parse_key(&p.month) else {
            continue;
        };
        if y == year && (1..=upto_month).contains(&m) {
            total += p.value;
            found = true;
        }
    }
    if !found {
        return None;
    }
    let month_name = MONTH_SHORT[(upto_month.saturating_sub(1).min(11)) as usize];
    Some(YtdCard {
        label: format!("Jan\u{2013}{month_name} {year}"),
        value: fmt_thousands_1dp(total),
    })
}

fn parse_key(key: &str) -> Option<(i32, u32)> {
    let y = key.get(0..4)?.parse::<i32>().ok()?;
    let m = key.get(5..7)?.parse::<u32>().ok()?;
    Some((y, m))
}

/// one decimal + thousands `,`
pub fn fmt_thousands_1dp(d: Decimal) -> String {
    let s = format!("{d:.1}");
    let (int_part, frac) = s.split_once('.').unwrap_or((&s, ""));
    let neg = int_part.starts_with('-');
    let digits = int_part.trim_start_matches('-');
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!(
        "{}{}{}{}",
        if neg { "-" } else { "" },
        grouped,
        if frac.is_empty() { "" } else { "." },
        frac
    )
}

fn monthly_comparison(monthly: &[MonthlyPoint], current_year: i32) -> Option<MonthlyComparison> {
    if monthly.is_empty() {
        return None;
    }

    let mut years: Vec<i32> = monthly
        .iter()
        .filter_map(|p| p.month.get(0..4).and_then(|y| y.parse::<i32>().ok()))
        .collect();
    years.sort_unstable();
    years.dedup();
    if years.is_empty() {
        return None;
    }
    let oldest_year = *years.first().unwrap();

    let max_value = monthly
        .iter()
        .map(|p| p.value)
        .max()
        .unwrap_or(Decimal::ZERO)
        .max(Decimal::ONE);
    let max_f = max_value.to_string().parse::<f64>().unwrap_or(1.0).max(1.0);

    let inner_w = INNER_W as f64;
    let inner_h = INNER_H as f64;
    let month_x = |m: usize| PAD_LEFT as f64 + ((m.saturating_sub(1)) as f64 / 11.0) * inner_w;

    let series = years
        .into_iter()
        .enumerate()
        .map(|(series_index, year)| {
            let mut points = Vec::new();
            for (m, _name) in MONTH_NAMES.iter().enumerate() {
                let key = format!("{year:04}-{:02}", m + 1);
                if let Some(p) = monthly.iter().find(|p| p.month == key) {
                    let v = p.value.to_string().parse::<f64>().unwrap_or(0.0);
                    let x = month_x(m + 1);
                    let y = PAD_TOP as f64 + inner_h - (v / max_f) * inner_h;
                    points.push(SeriesPoint {
                        x,
                        y,
                        month: key,
                        value: fmt3(p.value),
                    });
                }
            }
            let polyline = points
                .iter()
                .map(|p| format!("{:.3},{:.3}", p.x, p.y))
                .collect::<Vec<_>>()
                .join(" ");
            let legend_y = CHART_HEIGHT
                .saturating_sub(8)
                .saturating_sub(series_index as u32 * 14);
            YearSeries {
                year,
                color: year_color(year, current_year, oldest_year),
                points,
                polyline,
                legend_y,
            }
        })
        .collect();

    Some(MonthlyComparison {
        width: CHART_WIDTH,
        height: CHART_HEIGHT,
        pad_left: PAD_LEFT,
        pad_top: PAD_TOP,
        inner_w: INNER_W,
        inner_h: INNER_H,
        axis_y: (PAD_TOP + INNER_H) as f64,
        months: MONTH_NAMES.iter().map(|s| s.to_string()).collect(),
        series,
        current_year,
    })
}

fn annual_chart(monthly: &[MonthlyPoint], current_year: i32) -> Option<AnnualChart> {
    if monthly.is_empty() {
        return None;
    }
    let mut totals: std::collections::BTreeMap<i32, Decimal> = std::collections::BTreeMap::new();
    for p in monthly {
        if let Some(y) = p.month.get(0..4).and_then(|y| y.parse::<i32>().ok()) {
            *totals.entry(y).or_insert(Decimal::ZERO) += p.value;
        }
    }
    if totals.is_empty() {
        return None;
    }

    let years: Vec<i32> = totals.keys().copied().collect();
    let oldest_year = *years.first().unwrap();
    let max_total = totals
        .values()
        .copied()
        .max()
        .unwrap_or(Decimal::ZERO)
        .max(Decimal::ONE);
    let max_f = max_total.to_string().parse::<f64>().unwrap_or(1.0).max(1.0);

    let inner_w = INNER_W as f64;
    let inner_h = INNER_H as f64;
    let n = years.len().max(1) as f64;
    let slot = inner_w / n;
    let bar_w = (slot * 0.7).max(1.0);

    let bars = years
        .into_iter()
        .enumerate()
        .map(|(i, year)| {
            let total = totals.get(&year).copied().unwrap_or(Decimal::ZERO);
            let total_f = total.to_string().parse::<f64>().unwrap_or(0.0);
            let h = (total_f / max_f) * inner_h;
            let x = PAD_LEFT as f64 + slot * i as f64 + (slot - bar_w) / 2.0;
            let y = PAD_TOP as f64 + inner_h - h;
            AnnualBar {
                year,
                value: fmt3(total),
                x,
                y,
                w: bar_w,
                h,
                color: year_color(year, current_year, oldest_year),
            }
        })
        .collect();

    Some(AnnualChart {
        width: CHART_WIDTH,
        height: CHART_HEIGHT,
        pad_left: PAD_LEFT,
        pad_top: PAD_TOP,
        inner_w: INNER_W,
        inner_h: INNER_H,
        axis_y: (PAD_TOP + INNER_H) as f64,
        bars,
        current_year,
    })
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
