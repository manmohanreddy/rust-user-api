//! HTTP handlers — thin: extract input, call service, map to HTTP.
//! Extractors (`State`, `Path`, `Query`, `Json`) = model binding ([FromRoute], [FromQuery], [FromBody]).

use super::extract::{Json, Query};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};

use super::dto::{
    HealthResponse, PagedUsersResponse, UpsertUserRequest, UserListParams, UserResponse,
};
use crate::{
    error::{AppError, AppResult, ProblemDetails},
    state::AppState,
};

#[utoipa::path(
    post, path = "/api/v1/users", tag = "Users",
    request_body = UpsertUserRequest,
    security(("api_key" = [])),
    responses(
        (status = 201, description = "User created", body = UserResponse,
            headers(("Location" = String, description = "URL of the new user"), ("ETag" = String))),
        (status = 401, description = "Missing/invalid API key", body = ProblemDetails),
        (status = 409, description = "Email already exists", body = ProblemDetails),
        (status = 422, description = "Validation failed", body = ProblemDetails),
    )
)]
pub async fn create_user(
    State(state): State<AppState>,
    Json(req): Json<UpsertUserRequest>,
) -> AppResult<impl IntoResponse> {
    let user = state.users.create(req).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::LOCATION,
        header_value(&format!("/api/v1/users/{}", user.id)),
    );
    headers.insert(header::ETAG, etag(user.version));
    Ok((StatusCode::CREATED, headers, Json(UserResponse::from(user))))
}

#[utoipa::path(
    get, path = "/api/v1/users", tag = "Users",
    params(UserListParams),
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Paged list of users", body = PagedUsersResponse),
        (status = 401, description = "Missing/invalid API key", body = ProblemDetails),
    )
)]
pub async fn list_users(
    State(state): State<AppState>,
    Query(params): Query<UserListParams>,
) -> AppResult<Json<PagedUsersResponse>> {
    let page = state.users.list(params).await?;
    let total_pages = page.total.div_ceil(page.page_size as u64);
    Ok(Json(PagedUsersResponse {
        items: page.items.into_iter().map(UserResponse::from).collect(), // LINQ .Select().ToList()
        page: page.page,
        page_size: page.page_size,
        total_items: page.total,
        total_pages,
    }))
}

#[utoipa::path(
    get, path = "/api/v1/users/{id}", tag = "Users",
    params(("id" = String, Path, description = "User id (24-char hex ObjectId)")),
    security(("api_key" = [])),
    responses(
        (status = 200, description = "User found", body = UserResponse, headers(("ETag" = String))),
        (status = 401, description = "Missing/invalid API key", body = ProblemDetails),
        (status = 404, description = "Not found", body = ProblemDetails),
    )
)]
pub async fn get_user(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<impl IntoResponse> {
    let user = state.users.get(&id).await?;
    Ok((
        [(header::ETAG, etag(user.version))],
        Json(UserResponse::from(user)),
    ))
}

#[utoipa::path(
    put, path = "/api/v1/users/{id}", tag = "Users",
    params(
        ("id" = String, Path, description = "User id (24-char hex ObjectId)"),
        ("If-Match" = Option<String>, Header, description = "ETag from GET, e.g. \"1\" — enables optimistic concurrency"),
    ),
    request_body = UpsertUserRequest,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "User replaced", body = UserResponse, headers(("ETag" = String))),
        (status = 401, description = "Missing/invalid API key", body = ProblemDetails),
        (status = 404, description = "Not found", body = ProblemDetails),
        (status = 409, description = "Email already exists", body = ProblemDetails),
        (status = 412, description = "Version mismatch (stale If-Match)", body = ProblemDetails),
        (status = 422, description = "Validation failed", body = ProblemDetails),
    )
)]
pub async fn update_user(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<UpsertUserRequest>,
) -> AppResult<impl IntoResponse> {
    let expected_version = parse_if_match(&headers)?;
    let user = state.users.update(&id, req, expected_version).await?;
    Ok((
        [(header::ETAG, etag(user.version))],
        Json(UserResponse::from(user)),
    ))
}

#[utoipa::path(
    delete, path = "/api/v1/users/{id}", tag = "Users",
    params(("id" = String, Path, description = "User id (24-char hex ObjectId)")),
    security(("api_key" = [])),
    responses(
        (status = 204, description = "User deleted"),
        (status = 401, description = "Missing/invalid API key", body = ProblemDetails),
        (status = 404, description = "Not found", body = ProblemDetails),
    )
)]
pub async fn delete_user(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    state.users.delete(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Liveness: process is up (Kubernetes livenessProbe). No dependencies checked.
#[utoipa::path(get, path = "/health/live", tag = "Health",
    responses((status = 200, description = "Alive", body = HealthResponse)))]
pub async fn live() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// Readiness: dependencies reachable (Kubernetes readinessProbe).
#[utoipa::path(get, path = "/health/ready", tag = "Health",
    responses(
        (status = 200, description = "Ready", body = HealthResponse),
        (status = 503, description = "Database unreachable", body = HealthResponse),
    ))]
pub async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    match state.users.ready().await {
        Ok(()) => (StatusCode::OK, Json(HealthResponse { status: "ok" })),
        Err(e) => {
            tracing::warn!(error = %e, "readiness check failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(HealthResponse {
                    status: "unavailable",
                }),
            )
        }
    }
}

/// Prometheus scrape endpoint.
pub async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    match &state.metrics {
        Some(handle) => (StatusCode::OK, handle.render()),
        None => (StatusCode::NOT_FOUND, String::new()),
    }
}

fn etag(version: i64) -> HeaderValue {
    header_value(&format!("\"{version}\""))
}

fn header_value(s: &str) -> HeaderValue {
    HeaderValue::from_str(s).expect("valid header value")
}

/// `If-Match: "3"` -> Some(3). Absent -> None (last write wins).
fn parse_if_match(headers: &HeaderMap) -> AppResult<Option<i64>> {
    let Some(raw) = headers.get(header::IF_MATCH) else {
        return Ok(None);
    };
    raw.to_str()
        .ok()
        .map(|s| s.trim().trim_start_matches("W/").trim_matches('"'))
        .and_then(|s| s.parse().ok())
        .map(Some)
        .ok_or_else(|| AppError::BadRequest("If-Match must be an ETag like \"3\"".into()))
}
