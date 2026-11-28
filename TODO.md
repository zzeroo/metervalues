## Evolution

- Phase 4–7 of SSR + htmx migration done; see `src/web`, `templates/`.
- Phase 8+ ideas:
  - authentication + CSRF protection (currently **no auth**; CSP/`form-action` set)
  - inline per-field form validation; `HX-Retarget` / `htmx.config.responseHandling`
  - `HX-Refresh` for cross-meter CSV imports; `hx-trigger="..."` polling
  - re-render `#usage-*` out-of-band after reading changes on the dashboard
  - accessibility audit; focus management after swaps
  - meter reset / negative-consumption policy (currently dropped, `consumption >= 0`)

## Refactoring

- test isolation and automatic cleanup
  - consider wrapping each test in a transaction and rolling it back automatically
  - (partially addressed: `tests/database.rs` uses rolled-back txns; `/ui` tests self-clean; tests run against `metervalues_test`)
- ~~refinement: the duplicate meter_number currently produces a 500, although semantically it should probably become 409 Conflict.~~
  - RESOLVED: `AppError::from` maps Postgres `23505` -> `AppError::Conflict` -> 409 on `/api/*`, and `/ui/*` renders error toast + unchanged fragment (Phase 3). NOTE: original note said "500"; current `main` already returns 409; stale.
- `MeterInstance` model lacks `created_at` although the column + `RETURNING` exist; consider exposing it.
