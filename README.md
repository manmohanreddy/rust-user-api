# User API (Rust · Axum · MongoDB)

Enterprise-style CRUD service for user profiles (name, email, phone, address). It is built as a
learning project for C# developers, so the code comments map each Rust concept to its ASP.NET Core
counterpart.

## Stack

| Concern | Crate | C# / .NET equivalent |
|---|---|---|
| Async runtime | `tokio` | CLR thread pool / `Task` |
| Web framework | `axum` 0.8 | ASP.NET Core Minimal APIs |
| Middleware | `tower-http` | `app.UseXxx()` pipeline |
| Database | `mongodb` 3.x (official driver) | `MongoDB.Driver` |
| JSON | `serde` | System.Text.Json |
| Validation | `validator` | DataAnnotations / FluentValidation |
| Errors | `thiserror` → RFC 7807 | `ProblemDetails` |
| OpenAPI | `utoipa` + Swagger UI | Swashbuckle |
| Logging | `tracing` (pretty or JSON) | Serilog / ILogger |
| Metrics | `metrics` + Prometheus | prometheus-net / OpenTelemetry metrics |
| Tests | `cargo test`, `tower::oneshot` | xUnit + `WebApplicationFactory` |

## Architecture

```
HTTP ─► api (handlers, DTOs, middleware) ─► service (rules) ─► repository trait ─► MongoDB
                                                                        └─► InMemory (tests)
```

```
src/
  main.rs              process startup (Program.cs)
  lib.rs               library root, so tests can host the app
  config.rs            typed and validated settings from env / .env
  telemetry.rs         logging setup
  error.rs             AppError → RFC 7807 ProblemDetails
  domain.rs            domain model (no HTTP or DB types)
  service.rs           business rules: normalize, validate, paging
  repository/
    mod.rs             UserRepository trait (IUserRepository)
    mongo.rs           MongoDB implementation + persistence model + indexes
    in_memory.rs       fake for tests
  api/
    mod.rs             router, middleware pipeline, OpenAPI document
    handlers.rs        endpoints
    dto.rs             request/response contracts
    extract.rs         Json/Query extractors that return ProblemDetails
    middleware.rs      API-key auth, metrics
tests/
  api.rs               HTTP-level tests (in-memory, no DB)
  mongo_repository.rs  real MongoDB tests (#[ignore], opt-in)
```

## Enterprise features

- **Layered design.** The repository is a trait and the services are injected, so tests run without a database.
- **Security**
  - API-key authentication with constant-time comparison.
  - `deny_unknown_fields` blocks mass-assignment.
  - Search input is regex-escaped to prevent injection and ReDoS.
  - Request body size limit.
  - Sensitive headers are redacted from logs.
  - Logs contain user ids only, never PII.
- **Reliability**
  - Request timeout.
  - A panic returns a 500 instead of dropping the connection.
  - Graceful shutdown on SIGTERM or Ctrl+C.
  - Configurable Mongo pool and timeouts.
  - Startup fails fast on a bad config or an unreachable database.
- **Data integrity.** Unique email index (returns 409) and optimistic concurrency through `ETag` / `If-Match` (returns 412).
- **API quality**
  - RFC 7807 errors, with field-level validation details.
  - `Location` and `ETag` headers.
  - Pagination and search.
  - Versioned routes (`/api/v1`).
- **Observability**
  - `x-request-id` is generated or propagated and attached to every log line.
  - Logs can be JSON.
  - Prometheus RED metrics at `/metrics`.
  - Liveness and readiness probes.
- **Delivery**
  - Multi-stage distroless Docker image that runs as non-root.
  - docker-compose file.
  - CI pipeline: fmt, clippy `-D warnings`, tests with a Mongo service, `cargo audit`.

## Run locally

```powershell
Copy-Item .env.example .env     # then set API_KEYS (>= 16 chars)
cargo run
```

| URL | What |
|---|---|
| http://127.0.0.1:8080/swagger-ui | Swagger UI. Click **Authorize** and paste your API key. |
| http://127.0.0.1:8080/api-docs/openapi.json | OpenAPI spec |
| http://127.0.0.1:8080/health/live | liveness |
| http://127.0.0.1:8080/health/ready | readiness (pings MongoDB) |
| http://127.0.0.1:8080/metrics | Prometheus metrics |

## Endpoints (all require `X-API-Key`)

| Method | Path | Notes |
|---|---|---|
| POST | `/api/v1/users` | 201 + `Location` + `ETag`; 409 duplicate email; 422 validation |
| GET | `/api/v1/users?page=1&page_size=20&search=ada` | paged; search matches name or email |
| GET | `/api/v1/users/{id}` | 200 + `ETag`; 404 |
| PUT | `/api/v1/users/{id}` | full replace; optional `If-Match: "N"` → 412 if stale |
| DELETE | `/api/v1/users/{id}` | 204; 404 |

## Tests

```powershell
cargo test                                                     # unit + HTTP tests (no DB)
$env:MONGO_TEST_URI="mongodb://localhost:27017"; cargo test -- --include-ignored   # + real Mongo
```

## Configuration (env vars)

| Var | Default | |
|---|---|---|
| `MONGO_URI` | `mongodb://localhost:27017` | |
| `MONGO_DB` | `user_api` | |
| `MONGO_MAX_POOL_SIZE` | `50` | |
| `MONGO_CONNECT_TIMEOUT_SECS` | `5` | |
| `API_KEYS` | *(empty = auth off)* | comma-separated, each at least 16 chars |
| `APP_HOST` / `APP_PORT` | `127.0.0.1` / `8080` | |
| `LOG_FORMAT` | `pretty` | `json` for production |
| `RUST_LOG` | `rust_user_api=info,tower_http=info` | |
| `REQUEST_TIMEOUT_SECS` | `15` | |
| `MAX_BODY_BYTES` | `65536` | |
| `CORS_ALLOWED_ORIGINS` | *(empty = any)* | comma-separated |

## Next steps for production

- Replace the API key with JWT/OIDC (Entra ID, Okta) through `jsonwebtoken` and JWKS.
- Export traces to an OTLP collector with OpenTelemetry (`tracing-opentelemetry`).
- Add rate limiting at the gateway, or with `tower_governor`.
- Encrypt PII at rest (MongoDB CSFLE or Queryable Encryption) and add audit logging.
