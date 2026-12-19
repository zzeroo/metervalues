# Meter Values

Small **Rust + PostgreSQL** application for monthly **Electricity, Water and Gas** meter readings.

Server-rendered **HTML + askama**, interactive via **htmx** (no JS build, no client-side framework), with **server-rendered SVG charts** (two per meter: the last three years compared month-by-month, plus annual totals showing the overall trend; prorated consumption, partial current year marked; current year red, past years blue/green; year-to-date cards). `style.css` + self-hosted `htmx`; CSP `script-src 'self'`. A JSON API and CSV import/export remain available. No authentication yet.

## Data model

- `meters` — logical meter type (seeded `Electricity/kWh`, `Water/m³`, `Gas/m³`; more allowed).
- `meter_instances` — physical meter installed by a provider; `meter_number` (unique), `initial_reading`, `initial_reading_date`, `installed_at`, optional `removed_at`. **At most one active instance per meter.** A **provider meter exchange** removes the old instance and adds a new one in a transaction without breaking consumption.
- `readings` — per-instance readings; `UNIQUE (meter_instance_id, reading_date)`, `value >= 0`, `NUMERIC(14,3)`, `rust_decimal`.

Schema lives in `migrations/` (**SQLx**); applied automatically at startup. Consumption is computed per instance; daily usage can be **prorated across calendar months**; meter resets (negative deltas) are ignored.

## Development

```bash
cp .env.dev.example .env            # set PostgreSQL creds (DATABASE_URL, BIND_ADDRESS, RUST_LOG)
cargo run                           # default http://127.0.0.1:8000 ; auto-applies migrations
```

Pages: `GET /`, `GET /meters/{id}`, `/meter.html?id=X`→301; `GET /health`; static `/style.css`, `/htmx.min.js`, `/toast.js`, favicons, `/ *-template.csv`. JSON `/api/*`, CSV `/api/import/*`. `/ui/*` htmx endpoints (mutations + fragments + `/ui/import/*` multipart + `/ui/meters/{id}/usage`).

**Tests** (separate `metervalues_test` DB):

```bash
set -a; source .env.test; set +a; cargo test   # see .env.test.example
```

**Hygiene:** `cargo clippy --all-targets`, `cargo fmt`. Optional `scripts/clean-db.sh`, `scripts/seed-gui-test-data.sh`, `scripts/show-db.sh`. `bootstrap/` is local-only (gitignored). `cargo build --release`. **TODO.md** tracks known gaps.

## Docker

```bash
docker build -t metervalues .
docker run --rm -p 8000:8000 \
  -e DATABASE_URL=postgresql://USER:PASS@HOST:5432/metervalues \
  -e BIND_ADDRESS=0.0.0.0:8000 \
  metervalues
```

`Dockerfile` two-stage; runtime non-root; serves `static/`; **migrations applied at startup**; `GET /health`; `EXPOSE 8000`. PostgreSQL must be reachable at `DATABASE_URL`. **No secrets baked in** (pass `DATABASE_URL`; `.dockerignore` excludes `.env*`/target). `.env.prod.example` provided; **no reverse proxy included** (use your own TLS/proxy + restrict `BIND_ADDRESS`). Compose (optional): run a `postgres` service + this app, point `DATABASE_URL` at it.
