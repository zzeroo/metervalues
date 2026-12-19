//! Server-rendered usage + SVG chart (Phase 5).
//!
//! Builds a view model from `crate::usage` (pure data) and renders an SVG
//! string server-side, replacing the client-side `createUsageChart` in
//! `static/app.js`. Same CSS classes; same semantics (see `src/usage.rs`).
//! `viewBox 0 0 800 450`, padding top44/right20/bottom64/left60, inner
//! 720x342, `maxValue = max(max,1)`, x spread, `<title>` per point, `{:.3}`.
//!
//! PHASE-5 cleanups vs current JS (documented, not silent): uses exact
//! `rust_decimal`; `today` from `chrono::Local`; drops negative-consumption
//! (same `consumption >= 0` filter); unused `previousDate` not carried over;
//! monthly renders ALL months (current JS); "Last 12 months" rolling window
//! `date >= today-12mo`.

use rust_decimal::Decimal;

use crate::usage::{self, MonthlyPoint, ReadingPoint, UsageEntry};

pub const CHART_WIDTH: u32 = 800;
pub const CHART_HEIGHT: u32 = 450;
pub const PAD_TOP: u32 = 44;
pub const PAD_RIGHT: u32 = 20;
pub const PAD_BOTTOM: u32 = 64;
pub const PAD_LEFT: u32 = 60;
/// How many years the month-by-month line chart compares.
pub const MONTHLY_COMPARISON_YEARS: usize = 3;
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

fn trim_number(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn fmt_axis_value(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if v >= 1000.0 {
        return format!("{}K", trim_number(format!("{:.1}", v / 1000.0)));
    }
    if v >= 100.0 {
        return trim_number(format!("{v:.0}"));
    }
    if v >= 1.0 {
        return trim_number(format!("{v:.1}"));
    }
    trim_number(format!("{v:.3}"))
}

fn fmt_axis_tick(v: f64, unit: &str) -> String {
    let value = fmt_axis_value(v);
    if unit.is_empty() {
        value
    } else {
        format!("{value} {unit}")
    }
}

fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let magnitude = 10f64.powf(raw.log10().floor());
    let residual = raw / magnitude;
    let factor = if residual <= 1.0 {
        1.0
    } else if residual <= 2.0 {
        2.0
    } else if residual <= 2.5 {
        2.5
    } else if residual <= 5.0 {
        5.0
    } else {
        10.0
    };
    factor * magnitude
}

/// A round y-axis scale with four or five labelled grid lines.
fn axis_scale(max: Decimal, unit: &str) -> (f64, Vec<AxisTick>) {
    let max_f = max.to_string().parse::<f64>().unwrap_or(0.0).max(1.0);
    let step = nice_step(max_f / 4.0).max(f64::MIN_POSITIVE);
    let top = (max_f / step).ceil() * step;
    let top = if top < max_f { top + step } else { top };

    let mut ticks = Vec::new();
    let mut i = 0;
    while i <= 12 {
        let value = i as f64 * step;
        if value > top + step * 0.001 {
            break;
        }
        let y = PAD_TOP as f64 + INNER_H as f64 - (value / top) * INNER_H as f64;
        ticks.push(AxisTick {
            y,
            text: fmt_axis_tick(value, unit),
        });
        i += 1;
    }

    (top, ticks)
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
// Two server-rendered SVG charts per meter (no JS/Chart.js):
//   1. LINE: the last three years, aligned Jan..Dec, with labelled y-axis and
//      a legend. Colors: current year red, previous blue, one before green.
//   2. BAR: total consumption per year for the whole history (the overall
//      trend), with current year red and past years blue -> gray.
// Calculation = prorated daily (`usage::prorated_monthly`); the reading-date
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

/// Distinct colors for the month-by-month comparison chart. The current year
/// is red, the year before blue, and the year before that green, so all
/// compared years stay clearly visible (the annual bars use the gradient).
pub fn comparison_color(year: i32, current_year: i32) -> String {
    match current_year - year {
        0 => CURRENT_YEAR_COLOR.to_string(),
        1 => "#1f6feb".to_string(),
        2 => "#2e7d32".to_string(),
        _ => "#9e9e9e".to_string(),
    }
}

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

/// Horizontal grid line + its y-axis label.
#[derive(Debug, Clone)]
pub struct AxisTick {
    pub y: f64,
    pub text: String,
}

/// Label below the x-axis (month or year).
#[derive(Debug, Clone)]
pub struct AxisLabel {
    pub x: f64,
    pub y: f64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct YearSeries {
    pub year: i32,
    pub color: String,
    pub points: Vec<SeriesPoint>,
    /// Contiguous runs of points; a gap (missing month) splits the line.
    pub segments: Vec<String>,
    pub legend_x: f64,
    pub legend_text_x: f64,
    pub legend_y: f64,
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
    pub title: String,
    pub subtitle: String,
    pub y_ticks: Vec<AxisTick>,
    pub month_labels: Vec<AxisLabel>,
    pub months: Vec<String>,
    pub series: Vec<YearSeries>,
    pub current_year: i32,
}

#[derive(Debug, Clone)]
pub struct AnnualBar {
    pub year: i32,
    pub label: String,
    pub value: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub label_x: f64,
    pub label_y: f64,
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
    pub title: String,
    pub subtitle: String,
    pub y_ticks: Vec<AxisTick>,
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
        monthly: monthly_comparison(&monthly_points, current_year, unit),
        annual: annual_chart(&monthly_points, current_year, current_month, unit),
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

fn monthly_comparison(
    monthly: &[MonthlyPoint],
    current_year: i32,
    unit: &str,
) -> Option<MonthlyComparison> {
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

    // Compare the most recent years only; enough to see the trend, and the
    // legend still fits comfortably.
    let years: Vec<i32> = years
        .iter()
        .rev()
        .take(MONTHLY_COMPARISON_YEARS)
        .rev()
        .copied()
        .collect();
    let oldest_year = *years.first().unwrap();
    let newest_year = *years.last().unwrap();

    let max_value = monthly
        .iter()
        .map(|p| p.value)
        .max()
        .unwrap_or(Decimal::ZERO)
        .max(Decimal::ONE);
    let (axis_top, y_ticks) = axis_scale(max_value, unit);

    let inner_w = INNER_W as f64;
    let inner_h = INNER_H as f64;
    let axis_y = (PAD_TOP + INNER_H) as f64;
    let month_x = |m: usize| PAD_LEFT as f64 + (m as f64 / 11.0) * inner_w;

    let legend_y = (CHART_HEIGHT - 12) as f64;
    let item_w = 96.0;
    let legend_start = PAD_LEFT as f64 + (inner_w - item_w * years.len() as f64).max(0.0) / 2.0;

    let series = years
        .into_iter()
        .enumerate()
        .map(|(series_index, year)| {
            let mut points = Vec::new();
            let mut segments = Vec::new();
            let mut current_segment: Vec<String> = Vec::new();

            for m in 0..12 {
                let key = format!("{year:04}-{:02}", m + 1);
                if let Some(p) = monthly.iter().find(|p| p.month == key) {
                    let v = p.value.to_string().parse::<f64>().unwrap_or(0.0);
                    let x = month_x(m);
                    let y = PAD_TOP as f64 + inner_h - (v / axis_top) * inner_h;
                    current_segment.push(format!("{x:.3},{y:.3}"));
                    points.push(SeriesPoint {
                        x,
                        y,
                        month: key,
                        value: fmt3(p.value),
                    });
                } else if !current_segment.is_empty() {
                    segments.push(current_segment.join(" "));
                    current_segment.clear();
                }
            }
            if !current_segment.is_empty() {
                segments.push(current_segment.join(" "));
            }

            let legend_x = legend_start + series_index as f64 * item_w;
            YearSeries {
                year,
                color: comparison_color(year, current_year),
                points,
                segments,
                legend_x,
                legend_text_x: legend_x + 18.0,
                legend_y,
            }
        })
        .collect();

    let month_labels = MONTH_SHORT
        .iter()
        .enumerate()
        .map(|(m, name)| AxisLabel {
            x: month_x(m),
            y: axis_y + 18.0,
            text: (*name).to_string(),
        })
        .collect();

    Some(MonthlyComparison {
        width: CHART_WIDTH,
        height: CHART_HEIGHT,
        pad_left: PAD_LEFT,
        pad_top: PAD_TOP,
        inner_w: INNER_W,
        inner_h: INNER_H,
        axis_y,
        title: "Monthly consumption calculated from cumulative meter readings.".to_string(),
        subtitle: if oldest_year == newest_year {
            format!("{newest_year}")
        } else {
            format!("{oldest_year}\u{2013}{newest_year}: the same month across years.")
        },
        y_ticks,
        month_labels,
        months: MONTH_NAMES.iter().map(|s| s.to_string()).collect(),
        series,
        current_year,
    })
}

fn annual_chart(
    monthly: &[MonthlyPoint],
    current_year: i32,
    current_month: u32,
    unit: &str,
) -> Option<AnnualChart> {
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
    let (axis_top, y_ticks) = axis_scale(max_total, unit);

    let inner_w = INNER_W as f64;
    let inner_h = INNER_H as f64;
    let axis_y = (PAD_TOP + INNER_H) as f64;
    let n = years.len().max(1) as f64;
    let slot = inner_w / n;
    let bar_w = (slot * 0.7).max(1.0);
    let partial_year = years.contains(&current_year) && current_month < 12;

    let bars = years
        .into_iter()
        .enumerate()
        .map(|(i, year)| {
            let total = totals.get(&year).copied().unwrap_or(Decimal::ZERO);
            let total_f = total.to_string().parse::<f64>().unwrap_or(0.0);
            let h = (total_f / axis_top) * inner_h;
            let x = PAD_LEFT as f64 + slot * i as f64 + (slot - bar_w) / 2.0;
            let y = PAD_TOP as f64 + inner_h - h;
            let is_partial = partial_year && year == current_year;
            AnnualBar {
                year,
                label: if is_partial {
                    format!("{year}*")
                } else {
                    year.to_string()
                },
                value: fmt3(total),
                x,
                y,
                w: bar_w,
                h,
                label_x: x + bar_w / 2.0,
                label_y: axis_y + 18.0,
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
        axis_y,
        title: "Estimated annual consumption.".to_string(),
        subtitle: if partial_year {
            format!("{current_year} is a partial year.")
        } else {
            String::new()
        },
        y_ticks,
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

    fn mp(month: &str, value: &str) -> MonthlyPoint {
        MonthlyPoint {
            month: month.to_string(),
            value: Decimal::from_str_exact(value).unwrap(),
        }
    }

    #[test]
    fn monthly_chart_compares_last_three_years_and_aligns_months() {
        let monthly = vec![
            mp("2022-01", "10"),
            mp("2022-02", "20"),
            mp("2023-01", "11"),
            mp("2023-02", "21"),
            mp("2024-01", "12"),
            mp("2024-03", "23"), // gap in February
            mp("2025-01", "13"),
            mp("2025-02", "24"),
        ];

        let chart = monthly_comparison(&monthly, 2025, "kWh").unwrap();
        let years: Vec<i32> = chart.series.iter().map(|s| s.year).collect();
        assert_eq!(years, vec![2023, 2024, 2025]);

        let jan = chart.month_labels.first().unwrap();
        let dec = chart.month_labels.last().unwrap();
        assert_eq!(jan.text, "Jan");
        assert_eq!(dec.text, "Dec");
        assert!((jan.x - PAD_LEFT as f64).abs() < 1e-6);
        assert!((dec.x - (PAD_LEFT + INNER_W) as f64).abs() < 1e-6);

        let y2024 = chart.series.iter().find(|s| s.year == 2024).unwrap();
        assert_eq!(y2024.points.len(), 2);
        // January and March are not adjacent, so the line is split.
        assert_eq!(y2024.segments.len(), 2);

        assert_eq!(chart.series[0].color, "#2e7d32"); // two years ago
        assert_eq!(chart.series[1].color, "#1f6feb"); // previous year
        let current = chart.series.last().unwrap();
        assert_eq!(current.year, 2025);
        assert_eq!(current.color, CURRENT_YEAR_COLOR);
        assert!(!chart.y_ticks.is_empty());
    }

    #[test]
    fn annual_chart_totals_years_and_marks_partial_current_year() {
        let monthly = vec![
            mp("2024-01", "100"),
            mp("2024-02", "50"),
            mp("2025-01", "120"),
            mp("2026-01", "130"),
        ];

        let chart = annual_chart(&monthly, 2026, 6, "kWh").unwrap();
        let labels: Vec<&str> = chart.bars.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, vec!["2024", "2025", "2026*"]);
        assert_eq!(chart.bars[0].value, "150.000");
        assert_eq!(chart.subtitle, "2026 is a partial year.");
        assert!(chart.y_ticks.iter().any(|t| t.text.ends_with("kWh")));

        let complete = annual_chart(&monthly, 2026, 12, "kWh").unwrap();
        let labels: Vec<&str> = complete.bars.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, vec!["2024", "2025", "2026"]);
        assert!(complete.subtitle.is_empty());
    }

    #[test]
    fn ytd_cards_compare_same_month_range() {
        let monthly = vec![
            mp("2025-01", "10"),
            mp("2025-02", "20"),
            mp("2025-03", "30"),
            mp("2026-01", "40"),
        ];
        let charts = MeterCharts {
            meter_id: 1,
            meter_name: "M".to_string(),
            unit: "kWh".to_string(),
            monthly: monthly_comparison(&monthly, 2026, "kWh"),
            annual: annual_chart(&monthly, 2026, 3, "kWh"),
            ytd_last: ytd_card(&monthly, 2025, 3),
            ytd_current: ytd_card(&monthly, 2026, 3),
        };

        let last = charts.ytd_last.unwrap();
        assert_eq!(last.label, "Jan\u{2013}Mar 2025");
        assert_eq!(last.value, "60.0");

        let current = charts.ytd_current.unwrap();
        assert_eq!(current.label, "Jan\u{2013}Mar 2026");
        assert_eq!(current.value, "40.0");
    }

    #[test]
    fn axis_scale_uses_round_steps_and_includes_unit() {
        let (top, ticks) = axis_scale(Decimal::from_str_exact("3400").unwrap(), "kWh");
        assert_eq!(top, 4000.0);
        assert_eq!(ticks.first().unwrap().text, "0 kWh");
        assert_eq!(ticks.last().unwrap().text, "4K kWh");
    }
}
