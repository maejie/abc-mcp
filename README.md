# abc-mcp budget planning service (MVP)

This repository contains an activity-driven financial planning engine in Rust.

## Setup

```bash
rustup toolchain install stable
cargo --version
```

## Workspace layout

```text
budget-planning/
  Cargo.toml
  crates/
    budget-domain/
    budget-application/
    budget-infrastructure/
    budget-api/
  examples/
    rental-car-sample/
```

## Run tests

```bash
cargo test
```

## Run API server

```bash
cargo run -p budget-api
```

Health check:

```bash
curl http://localhost:3000/health
```

## Execute rental car sample scenario

Use the API endpoints to create:

1. Budget model (`POST /budget-models`)
2. Chart of accounts and accounts (`POST /charts-of-accounts`, `POST /accounts`)
3. Activities (`POST /activities`)
4. Forecast (`POST /time-series-forecasts`)
5. Formula templates (`POST /formula-templates`)
6. Assumptions (`POST /assumption-versions`)
7. Scenario and selections (`POST /scenarios`, `POST /scenarios/{id}/selections`)
8. Run scenario (`POST /scenarios/{id}/run`)

Then retrieve statements:

- `GET /budget-runs/{id}/income-statement`
- `GET /budget-runs/{id}/balance-sheet`
- `GET /budget-runs/{id}/cash-flow-statement`

A complete executable sample data flow is covered in integration tests:

- `crates/budget-infrastructure/tests/scenario_tests.rs`

## Example statement output (excerpt)

```json
{
  "account_code": "RentalRevenue",
  "period": "2027-04",
  "amount": 12000
}
```

```json
{
  "account_code": "Cash",
  "period": "2027-05",
  "ending_balance": 6200
}
```

```json
{
  "category": "operating",
  "account_code": "Cash",
  "period": "2027-05",
  "amount": 12000
}
```

## Future MCP integration policy

The service is intentionally MCP-independent in MVP.
Future work will add an MCP adapter layer on top of the existing REST/application layers, reusing the same domain model, scenario runner, and repository traits.
