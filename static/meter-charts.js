/* ============================================
   METER CONSUMPTION CHARTS (all meter types)
   Requires Chart.js (vendored /chart.umd.min.js)

   Faithful generalization of the reference
   "electricity" example:
     - works for ANY meter type; `unit` is meter.unit
     - TWO charts per meter on the index page:
         1. monthly comparison (line, per year)
         2. annual consumption (bar, per year)
     - proportional daily proration across months
     - each meter_instances processed SEPARATELY
       (provider replacement doesn't break consumption)
     - UTC day math, YYYY-MM keys
     - ignore elapsedDays <= 0 and difference < 0 (resets)
     - Number(...), toFixed(1)
     - readings from the existing JSON API:
         /api/meters/{id}/instances
         /api/meter-instances/{id}/readings
   ============================================ */

(function () {
    "use strict";

    // canvas id -> Chart instance
    const chartInstances = new Map();

    /* Convert YYYY-MM-DD to a UTC day number */
    function dateToDay(dateString) {
        const [year, month, day] = dateString.substring(0, 10)
            .split("-").map(Number);

        return Math.floor(Date.UTC(year, month - 1, day) / 86400000);
    }

    /* Convert UTC day number to Date */
    function dayToDate(day) {
        return new Date(day * 86400000);
    }

    /* Format YYYY-MM */
    function monthKey(date) {
        return `${date.getUTCFullYear()}-${String(
            date.getUTCMonth() + 1
        ).padStart(2, "0")}`;
    }

    /* Return first day of the next month */
    function nextMonthDay(year, month) {
        return dateToDay(
            `${year}-${String(month + 1).padStart(2, "0")}-01`
        );
    }

    /*
     * Calculate monthly consumption.
     *
     * Each meter instance is processed separately.
     * Consumption is distributed proportionally
     * across the days between readings.
     */
    function calculateConsumption(instances) {

        const monthlyConsumption = {};

        for (const instance of instances) {

            const readings = [...instance.readings]
                .map(r => ({
                    date: r.reading_date,
                    value: Number(r.value)
                }))
                .filter(r =>
                    r.date &&
                    Number.isFinite(r.value)
                )
                .sort((a, b) =>
                    a.date.localeCompare(b.date)
                );

            for (let i = 1; i < readings.length; i++) {

                const previous = readings[i - 1];
                const current = readings[i];

                const startDay = dateToDay(previous.date);
                const endDay = dateToDay(current.date);

                const difference = current.value - previous.value;
                const elapsedDays = endDay - startDay;

                // Ignore invalid intervals and meter resets
                if (elapsedDays <= 0 || difference < 0) {
                    continue;
                }

                const dailyConsumption = difference / elapsedDays;

                // Split interval across calendar months
                let cursor = startDay;

                while (cursor < endDay) {

                    const date = dayToDate(cursor);
                    const year = date.getUTCFullYear();
                    const month = date.getUTCMonth() + 1;

                    const key = monthKey(date);
                    const monthEnd = nextMonthDay(year, month);

                    const segmentEnd = Math.min(
                        monthEnd,
                        endDay
                    );

                    const daysInSegment = segmentEnd - cursor;

                    monthlyConsumption[key] =
                        (monthlyConsumption[key] || 0) +
                        dailyConsumption * daysInSegment;

                    cursor = segmentEnd;
                }
            }
        }

        return monthlyConsumption;
    }

    /*
     * Generate monthly and annual datasets.
     */
    function prepareChartData(monthlyConsumption) {

        const years = [
            ...new Set(
                Object.keys(monthlyConsumption)
                    .map(key => Number(key.substring(0, 4)))
            )
        ].sort((a, b) => a - b);

        const monthNames = [
            "January", "February", "March",
            "April", "May", "June",
            "July", "August", "September",
            "October", "November", "December"
        ];

        // Monthly comparison
        const monthlyDatasets = years.map(year => ({
            label: String(year),
            data: monthNames.map((_, index) => {
                const key = `${year}-${String(index + 1).padStart(2, "0")}`;
                return monthlyConsumption[key] !== undefined
                    ? Number(monthlyConsumption[key].toFixed(1))
                    : null;
            }),
            tension: 0.3,
            spanGaps: false
        }));

        // Annual consumption
        const annualDatasets = years.map(year => {
            const total = Object.entries(monthlyConsumption)
                .filter(([key]) => Number(key.substring(0, 4)) === year)
                .reduce((sum, [, value]) => sum + value, 0);

            return Number(total.toFixed(1));
        });

        return {
            years,
            monthNames,
            monthlyDatasets,
            annualDatasets
        };
    }

    /*
     * Render both charts for one meter.
     */
    function renderMeterCharts(meterId, unit, monthlyConsumption) {

        const data = prepareChartData(monthlyConsumption);

        const monthlyCanvasId = `meterMonthlyChart-${meterId}`;
        const annualCanvasId = `meterAnnualChart-${meterId}`;

        // Destroy previous charts before re-rendering
        chartInstances.get(monthlyCanvasId)?.destroy();
        chartInstances.get(annualCanvasId)?.destroy();
        chartInstances.delete(monthlyCanvasId);
        chartInstances.delete(annualCanvasId);

        // Chart 1: Monthly comparison
        const monthlyCanvas = document.getElementById(monthlyCanvasId);

        if (monthlyCanvas) {
            chartInstances.set(monthlyCanvasId, new Chart(monthlyCanvas, {
                type: "line",
                data: {
                    labels: data.monthNames,
                    datasets: data.monthlyDatasets
                },
                options: {
                    responsive: true,
                    interaction: {
                        mode: "index",
                        intersect: false
                    },
                    plugins: {
                        legend: {
                            position: "bottom"
                        },
                        tooltip: {
                            callbacks: {
                                label: context =>
                                    `${context.dataset.label}: ${context.parsed.y?.toFixed(1) ?? "-"} ${unit}`
                            }
                        }
                    },
                    scales: {
                        y: {
                            beginAtZero: true,
                            title: {
                                display: true,
                                text: `Consumption (${unit})`
                            }
                        }
                    }
                }
            }));
        }

        // Chart 2: Annual consumption
        const annualCanvas = document.getElementById(annualCanvasId);

        if (annualCanvas) {
            chartInstances.set(annualCanvasId, new Chart(annualCanvas, {
                type: "bar",
                data: {
                    labels: data.years.map(String),
                    datasets: [{
                        label: "Annual consumption",
                        data: data.annualDatasets
                    }]
                },
                options: {
                    responsive: true,
                    plugins: {
                        legend: {
                            display: false
                        },
                        tooltip: {
                            callbacks: {
                                label: context =>
                                    `${context.parsed.y.toFixed(1)} ${unit}`
                            }
                        }
                    },
                    scales: {
                        y: {
                            beginAtZero: true,
                            title: {
                                display: true,
                                text: `Consumption (${unit})`
                            }
                        }
                    }
                }
            }));
        }
    }

    /*
     * Load readings for all instances of a meter, then render both charts.
     */
    async function loadMeterCharts(meterId, unit) {

        try {
            const response = await fetch(
                `/api/meters/${meterId}/instances`
            );

            if (!response.ok) {
                throw new Error("Could not load meter instances");
            }

            const instances = await response.json();

            const instancesWithReadings = await Promise.all(
                instances.map(async instance => {

                    const response = await fetch(
                        `/api/meter-instances/${instance.id}/readings`
                    );

                    if (!response.ok) {
                        throw new Error(
                            `Could not load readings for instance ${instance.id}`
                        );
                    }

                    return {
                        ...instance,
                        readings: await response.json()
                    };
                })
            );

            const monthlyConsumption =
                calculateConsumption(instancesWithReadings);

            renderMeterCharts(meterId, unit, monthlyConsumption);

        } catch (error) {
            console.error(
                `Meter chart error (meter ${meterId}):`,
                error
            );
        }
    }

    window.loadMeterCharts = loadMeterCharts;
})();

// auto-init on load (no inline <script>; CSP script-src 'self').
function __initMeterCharts() {
    document.querySelectorAll("canvas[data-meter-id]").forEach(function (canvas) {
        window.loadMeterCharts(canvas.dataset.meterId, canvas.dataset.meterUnit || "");
    });
}

if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", __initMeterCharts);
} else {
    __initMeterCharts();
}

// htmx (hx-boost / swaps) may replace canvases; re-init after swaps.
document.body && document.body.addEventListener("htmx:load", __initMeterCharts);
