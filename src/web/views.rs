//! View models for templates. Plain data; no DB, no HTTP. Strings are
//! pre-formatted so templates stay trivial and escaping is uniform.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::models::{Meter, MeterInstance};

#[derive(Debug, Clone)]
pub struct MeterCard {
    pub id: i64,
    pub name: String,
    pub unit: String,
}

impl MeterCard {
    pub fn from_meter(m: &Meter) -> Self {
        Self {
            id: m.id,
            name: m.name.clone(),
            unit: m.unit.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DashboardView {
    pub meters: Vec<MeterCard>,
    pub today: String,
    /// pre-rendered `usage_section.html` strings, one per meter (Phase 5)
    pub usages: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct InstanceRow {
    pub id: i64,
    pub meter_number: String,
    pub initial_reading: String,
    pub initial_reading_date: String,
    pub installed_at: String,
    pub removed_at: Option<String>,
    pub active: bool,
    pub status_label: String,
}

impl InstanceRow {
    pub fn from_instance(i: &MeterInstance) -> Self {
        let active = i.removed_at.is_none();
        Self {
            id: i.id,
            meter_number: i.meter_number.clone(),
            initial_reading: fmt_decimal(i.initial_reading),
            initial_reading_date: fmt_date(i.initial_reading_date),
            installed_at: fmt_date(i.installed_at),
            removed_at: i.removed_at.map(fmt_date),
            active,
            status_label: if active {
                "Status: Active".to_string()
            } else {
                format!(
                    "Removed: {}",
                    i.removed_at.map(fmt_date).unwrap_or_default()
                )
            },
        }
    }
}

/// Sort like the current frontend: active first, then `installed_at` desc.
pub fn sort_instances(mut rows: Vec<InstanceRow>) -> Vec<InstanceRow> {
    rows.sort_by(|a, b| match (a.active, b.active) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => b.installed_at.cmp(&a.installed_at),
    });
    rows
}

#[derive(Debug, Clone)]
pub struct ReadingRow {
    pub reading_date: String,
    pub meter_number: String,
    pub value: String,
}

/// Newest reading first (current frontend sorts descending by date).
pub fn sort_readings_newest_first(mut rows: Vec<ReadingRow>) -> Vec<ReadingRow> {
    rows.sort_by(|a, b| b.reading_date.cmp(&a.reading_date));
    rows
}

#[derive(Debug, Clone)]
pub struct MeterDetailView {
    pub meter: MeterCard,
    pub instances: Vec<InstanceRow>,
    pub readings: Vec<ReadingRow>,
    pub has_active: bool,
    pub today: String,
    pub reading_form: Option<ReadingFormView>,
}

/// `id="meter-instances-section"` fragment view.
#[derive(Debug, Clone)]
pub struct InstancesSection {
    pub meter: MeterCard,
    pub instances: Vec<InstanceRow>,
    pub today: String,
}

/// `id="reading-form"` fragment view.
#[derive(Debug, Clone)]
pub struct ReadingFormView {
    pub active_instance_id: i64,
    pub unit: String,
    pub today: String,
    pub error: Option<String>,
    /// render `hx-swap-oob="true"` for out-of-band swaps
    pub oob: bool,
}

/// `id="meters-list"` fragment view.
#[derive(Debug, Clone)]
pub struct MetersListView {
    pub meters: Vec<MeterCard>,
}

/// `id="readings"` fragment view.
#[derive(Debug, Clone)]
pub struct ReadingsView {
    pub unit: String,
    pub readings: Vec<ReadingRow>,
}

pub fn fmt_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn fmt_decimal(d: Decimal) -> String {
    d.to_string()
}
