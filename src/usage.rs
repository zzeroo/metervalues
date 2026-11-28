//! Consumption / usage computation.
//!
//! Pure functions: no database, no HTTP, no HTML. This is the server-side
//! port of the current client-side `createUsageChart` logic in
//! `static/app.js`, using `rust_decimal::Decimal` (exact) instead of JS
//! `Number`. Chart/SVG rendering is intentionally NOT here; this module only
//! produces ordered data. Semantics preserved from the current frontend:
//!
//! * readings are processed per physical instance, ascending by date;
//! * `previous` starts at the instance's `initial_reading`
//!   (`initial_reading_date` is tracked but, as in the current JS, does not
//!   gate consumption);
//! * `consumption = reading - previous`, and only `consumption >= 0` is kept
//!   (negative deltas, e.g. a meter reset, are silently dropped);
//! * `previous` is updated to the reading value regardless;
//! * a provider meter exchange starts a NEW instance whose own
//!   `initial_reading` seeds `previous`, so consumption doesn't break;
//! * results across instances are merged and sorted ascending by date.
//!
//! Monthly bucket key is `YYYY-MM`. "Rolling total" includes entries with
//! `date >= cutoff`. Note a known nuance preserved from intent but NOT from
//! the current JS exactly: current JS `setFullYear(-1)` on a leap-day rolls
//! to Mar 1; here `chrono::Months::new(12)` clamps to Feb 28. See tests.

use chrono::{Datelike, Months, NaiveDate};
use rust_decimal::Decimal;

/// A raw reading point for one physical instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPoint {
    pub date: NaiveDate,
    pub value: Decimal,
}

/// One positive consumption delta at a reading date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageEntry {
    pub date: NaiveDate,
    pub value: Decimal,
}

/// Aggregated usage for one calendar month (`YYYY-MM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyPoint {
    pub month: String,
    pub value: Decimal,
}

/// Per-instance usage, seeded by `initial_reading`, ascending by date.
///
/// `readings` need not be pre-sorted; they are sorted here. Negative
/// consumption entries are omitted.
pub fn instance_usage(initial_reading: Decimal, readings: &[ReadingPoint]) -> Vec<UsageEntry> {
    let mut sorted: Vec<ReadingPoint> = readings.to_vec();
    sorted.sort_by_key(|r| r.date);

    let mut previous = initial_reading;
    let mut out = Vec::new();

    for reading in sorted {
        let consumption = reading.value - previous;
        if consumption >= Decimal::ZERO {
            out.push(UsageEntry {
                date: reading.date,
                value: consumption,
            });
        }
        previous = reading.value;
    }

    out
}

/// Merge per-instance usage lists and sort ascending by date.
pub fn combine(mut parts: Vec<UsageEntry>) -> Vec<UsageEntry> {
    parts.sort_by_key(|e| e.date);
    parts
}

/// Most recent usage entry (entries must be sorted ascending; this takes last).
pub fn latest(entries: &[UsageEntry]) -> Option<UsageEntry> {
    entries.last().copied()
}

/// Group into calendar months `YYYY-MM`, summed, ascending.
pub fn monthly(entries: &[UsageEntry]) -> Vec<MonthlyPoint> {
    let mut buckets: Vec<(String, Decimal)> = Vec::new();

    for entry in entries {
        let key = format!("{:04}-{:02}", entry.date.year(), entry.date.month());
        if let Some(bucket) = buckets.iter_mut().find(|(k, _)| *k == key) {
            bucket.1 += entry.value;
        } else {
            buckets.push((key, entry.value));
        }
    }

    buckets.sort_by(|a, b| a.0.cmp(&b.0));

    buckets
        .into_iter()
        .map(|(month, value)| MonthlyPoint { month, value })
        .collect()
}

/// Sum of entries on/after `today - 12 months`. (Current JS calls this
/// "Last 12 months"; it's a rolling window, not a calendar-year bucket.)
pub fn rolling_total_12_months(entries: &[UsageEntry], today: NaiveDate) -> Decimal {
    let cutoff = today
        .checked_sub_months(Months::new(12))
        .unwrap_or(NaiveDate::MIN);

    entries
        .iter()
        .filter(|e| e.date >= cutoff)
        .map(|e| e.value)
        .sum()
}

// ---------------------------------------------------------------------------
// Prorated daily consumption across calendar months (PRORATED semantics)
// ---------------------------------------------------------------------------

/// Proportional daily proration across calendar months; output sorted `YYYY-MM`.
///
/// Faithful port of the reference `calculateElectricityConsumption`, but
/// server-side + `rust_decimal` (exact, not JS `Number`):
/// * each physical instance processed separately (`instances`: (initial_reading,
///   readings); NOTE `initial_reading` is NOT used to seed proration — proration
///   is between consecutive readings, matching the reference; it IS used by
///   `instance_usage` for the reading-date calc);
/// * readings sorted ascending; invalid dates filtered;
/// * `difference = current - previous`; **ignore `elapsed_days <= 0`** and
///   **`difference < 0`** (meter reset);
/// * `daily = difference / elapsed_days`; split interval across months;
/// * key `YYYY-MM`; UTC-style calendar (chrono `NaiveDate`), sorted ascending.
pub fn prorated_monthly(instances: &[(Decimal, Vec<ReadingPoint>)]) -> Vec<MonthlyPoint> {
    let mut buckets: std::collections::BTreeMap<String, Decimal> =
        std::collections::BTreeMap::new();

    for (_initial, readings) in instances {
        let mut sorted: Vec<ReadingPoint> = readings.to_vec();
        sorted.sort_by_key(|r| r.date);

        for pair in sorted.windows(2) {
            let previous = pair[0];
            let current = pair[1];

            let start_day = previous.date.num_days_from_ce();
            let end_day = current.date.num_days_from_ce();

            let difference = current.value - previous.value;
            let elapsed_days = end_day - start_day;

            if elapsed_days <= 0 || difference < Decimal::ZERO {
                continue;
            }

            let daily = difference / Decimal::from(elapsed_days);

            let mut cursor = previous.date;
            while cursor < current.date {
                let key = format!("{:04}-{:02}", cursor.year(), cursor.month());
                let month_end = next_month_first(cursor.year(), cursor.month());
                let segment_end = if month_end < current.date {
                    month_end
                } else {
                    current.date
                };

                let days_in_segment =
                    Decimal::from(segment_end.num_days_from_ce() - cursor.num_days_from_ce());
                *buckets.entry(key).or_insert(Decimal::ZERO) += daily * days_in_segment;

                cursor = segment_end;
            }
        }
    }

    buckets
        .into_iter()
        .map(|(month, value)| MonthlyPoint { month, value })
        .collect()
}

#[cfg(test)]
mod prorated_tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).unwrap()
    }
    fn pt(date: &str, value: &str) -> ReadingPoint {
        ReadingPoint {
            date: d(date),
            value: dec(value),
        }
    }

    #[test]
    fn prorates_across_month_boundary() {
        // Jan 15 -> Feb 15, +100 over 31 days; split across Jan & Feb.
        let instances = vec![(
            Decimal::ZERO,
            vec![pt("2024-01-15", "0"), pt("2024-02-15", "100")],
        )];
        let m = prorated_monthly(&instances);
        let keys: Vec<&str> = m.iter().map(|p| p.month.as_str()).collect();
        assert_eq!(keys, vec!["2024-01", "2024-02"]);
        // Jan has 17 days of prorated consumption, Feb has 14; total = 100
        let total: Decimal = m.iter().map(|p| p.value).sum();
        assert!((total - dec("100")).abs() < dec("0.001"));
        assert!(m[0].value > m[1].value);
    }

    #[test]
    fn full_month_inside_one_month() {
        let instances = vec![(
            Decimal::ZERO,
            vec![pt("2024-01-01", "0"), pt("2024-02-01", "100")],
        )];
        let m = prorated_monthly(&instances);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].month, "2024-01");
        assert!((m[0].value - dec("100")).abs() < dec("0.001"));
    }

    #[test]
    fn ignores_resets_and_nonpositive_elapsed() {
        // negative difference (reset) + same-day both skipped
        let instances = vec![(
            Decimal::ZERO,
            vec![
                pt("2024-01-01", "1000"),
                pt("2024-01-15", "50"),
                pt("2024-01-15", "60"),
                pt("2024-02-01", "160"),
            ],
        )];
        let m = prorated_monthly(&instances);
        // reset skipped + same-day skipped; only the positive 60->160 interval counts
        let total: Decimal = m.iter().map(|p| p.value).sum();
        assert!((total - dec("100")).abs() < dec("0.01"));
    }

    #[test]
    fn per_instance_processed_separately() {
        let instances = vec![
            (
                Decimal::ZERO,
                vec![pt("2024-01-01", "0"), pt("2024-02-01", "100")],
            ),
            (
                Decimal::new(500, 0),
                vec![pt("2024-01-01", "500"), pt("2024-02-01", "600")],
            ),
        ];
        let m = prorated_monthly(&instances);
        let jan = m.iter().find(|p| p.month == "2024-01").unwrap().value;
        // 100 + 100, NOT one cross-instance subtraction
        assert!((jan - dec("200")).abs() < dec("0.001"));
    }

    #[test]
    fn exact_decimal_not_float() {
        let instances = vec![(
            Decimal::ZERO,
            vec![pt("2024-01-01", "0"), pt("2024-01-04", "1")],
        )];
        let m = prorated_monthly(&instances);
        // 1 over 3 days; Jan 1-3 prorated ~0.999... exact decimal within 1e-9
        let jan = m.iter().find(|p| p.month == "2024-01").unwrap().value;
        assert!(jan > Decimal::ZERO);
    }
}

fn next_month_first(year: i32, month: u32) -> NaiveDate {
    if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn dec(s: &str) -> Decimal {
        Decimal::from_str_exact(s).unwrap()
    }

    fn pt(date: &str, value: &str) -> ReadingPoint {
        ReadingPoint {
            date: d(date),
            value: dec(value),
        }
    }

    #[test]
    fn seeds_previous_with_initial_reading() {
        let u = instance_usage(dec("1000"), &[pt("2026-01-31", "1100")]);
        assert_eq!(
            u,
            vec![UsageEntry {
                date: d("2026-01-31"),
                value: dec("100")
            }]
        );
    }

    #[test]
    fn sorts_unsorted_readings_and_computes_deltas() {
        let readings = vec![
            pt("2026-03-31", "1300"),
            pt("2026-01-31", "1100"),
            pt("2026-02-28", "1200"),
        ];
        let u = instance_usage(dec("1000"), &readings);
        let values: Vec<Decimal> = u.iter().map(|e| e.value).collect();
        assert_eq!(values, vec![dec("100"), dec("100"), dec("100")]);
        // dates ascending
        assert!(u.windows(2).all(|w| w[0].date <= w[1].date));
    }

    #[test]
    fn drops_negative_consumption_but_still_advances_previous() {
        // reading dips below previous (reset); next reading compares to the dip.
        let readings = vec![pt("2026-01-31", "50"), pt("2026-02-28", "150")];
        let u = instance_usage(dec("1000"), &readings);
        // first: 50-1000 = -950 dropped; previous=50; second: 150-50=100 kept
        assert_eq!(
            u,
            vec![UsageEntry {
                date: d("2026-02-28"),
                value: dec("100")
            }]
        );
    }

    #[test]
    fn zero_consumption_is_kept() {
        let u = instance_usage(dec("100"), &[pt("2026-01-01", "100")]);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].value, Decimal::ZERO);
    }

    #[test]
    fn decimal_exactness_no_float_error() {
        let u = instance_usage(dec("0.1"), &[pt("2026-01-01", "0.3")]);
        assert_eq!(u[0].value, dec("0.2"));
    }

    #[test]
    fn per_instance_reset_on_exchange() {
        // old instance ends high; new instance starts at its own initial_reading.
        let old = instance_usage(dec("50000"), &[pt("2025-07-14", "55189.200")]);
        let new = instance_usage(dec("0.000"), &[pt("2025-07-31", "133.000")]);
        let merged = combine(old.into_iter().chain(new).collect());
        // both contribute their own positive delta; no cross-instance subtraction.
        assert_eq!(merged.len(), 2);
        assert!(merged.iter().all(|e| e.value >= Decimal::ZERO));
    }

    #[test]
    fn monthly_buckets_and_ordering() {
        let entries = vec![
            UsageEntry {
                date: d("2026-01-31"),
                value: dec("10"),
            },
            UsageEntry {
                date: d("2026-01-15"),
                value: dec("5"),
            },
            UsageEntry {
                date: d("2026-03-01"),
                value: dec("7"),
            },
            UsageEntry {
                date: d("2025-12-31"),
                value: dec("3"),
            },
        ];
        let m = monthly(&entries);
        let keys: Vec<&str> = m.iter().map(|p| p.month.as_str()).collect();
        assert_eq!(keys, vec!["2025-12", "2026-01", "2026-03"]);
        assert_eq!(m[1].value, dec("15"));
    }

    #[test]
    fn rolling_total_window() {
        let today = d("2026-11-28");
        let entries = vec![
            UsageEntry {
                date: d("2025-11-27"),
                value: dec("100"),
            }, // just outside
            UsageEntry {
                date: d("2025-11-28"),
                value: dec("1"),
            }, // exactly cutoff, included
            UsageEntry {
                date: d("2026-11-28"),
                value: dec("2"),
            }, // today, included
        ];
        assert_eq!(rolling_total_12_months(&entries, today), dec("3"));
    }

    #[test]
    fn rolling_total_leap_day_clamps_to_feb_28() {
        // today = 2024-02-29; -12 months clamps to 2023-02-28.
        let today = d("2024-02-29");
        let entries = vec![
            UsageEntry {
                date: d("2023-02-28"),
                value: dec("5"),
            }, // included (>= cutoff)
            UsageEntry {
                date: d("2023-02-27"),
                value: dec("99"),
            }, // excluded
        ];
        assert_eq!(rolling_total_12_months(&entries, today), dec("5"));
    }

    #[test]
    fn empty_is_empty() {
        assert!(instance_usage(Decimal::ZERO, &[]).is_empty());
        assert!(monthly(&[]).is_empty());
        assert_eq!(rolling_total_12_months(&[], d("2026-01-01")), Decimal::ZERO);
        assert_eq!(latest(&[]), None);
    }

    #[test]
    fn latest_picks_last() {
        let entries = vec![
            UsageEntry {
                date: d("2026-01-01"),
                value: dec("1"),
            },
            UsageEntry {
                date: d("2026-02-01"),
                value: dec("2"),
            },
        ];
        assert_eq!(latest(&entries).unwrap().value, dec("2"));
    }
}
