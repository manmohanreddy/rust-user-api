//! Router, middleware pipeline and OpenAPI document.
//! C# analogy: the `app.UseXxx()` / `app.MapXxx()` section of Program.cs + Swashbuckle config.

pub mod dto;
pub mod extract;
pub mod handlers;
pub mod middleware;

use std::time::Duration;

use axum::{
    Router,
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{from_fn, from_fn_with_state},
    routing::get,
};
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    limit::RequestBodyLimitLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    timeout::TimeoutLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;
use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, SecurityScheme},
};
use utoipa_swagger_ui::SwaggerUi;

use crate::{error::ProblemDetails, state::AppState};

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

#[derive(OpenApi)]
#[openapi(
    info(
        title = "User API",
        version = "1.0.0",
        description = "Enterprise-style CRUD service for user profiles (Rust · Axum · MongoDB).\n\n\
                       Click **Authorize** and enter your `X-API-Key` to call `/api/v1/*`."
    ),
    paths(
        handlers::create_user,
        handlers::list_users,
        handlers::get_user,
        handlers::update_user,
        handlers::delete_user,
        handlers::live,
        handlers::ready,
    ),
    components(schemas(ProblemDetails)),
    modifiers(&SecurityAddon),
    tags(
        (name = "Users", description = "Create, read, update and delete users"),
        (name = "Health", description = "Liveness / readiness probes"),
    )
)]
pub struct ApiDoc;

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "api_key",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("X-API-Key"))),
        );
    }
}

pub fn router(state: AppState) -> Router {
    let settings = state.settings.clone();

    let users_api = Router::new()
        .route(
            "/users",
            get(handlers::list_users).post(handlers::create_user),
        )
        .route(
            "/users/{id}",
            get(handlers::get_user)
                .put(handlers::update_user)
                .delete(handlers::delete_user),
        )
        .route_layer(from_fn_with_state(
            state.clone(),
            middleware::require_api_key,
        ));

    let cors = {
        let origins = if settings.cors_allowed_origins.is_empty() {
            AllowOrigin::any()
        } else {
            AllowOrigin::list(
                settings
                    .cors_allowed_origins
                    .iter()
                    .filter_map(|o| HeaderValue::from_str(o).ok()),
            )
        };
        CorsLayer::new()
            .allow_origin(origins)
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([
                header::CONTENT_TYPE,
                header::IF_MATCH,
                HeaderName::from_static("x-api-key"),
            ])
            .expose_headers([header::ETAG, header::LOCATION, REQUEST_ID])
            .max_age(Duration::from_secs(3600))
    };

    // Layers wrap bottom-up: the LAST `.layer()` is the OUTERMOST (runs first on the request).
    Router::new()
        .nest("/api/v1", users_api)
        .route("/health/live", get(handlers::live))
        .route("/health/ready", get(handlers::ready))
        .route("/metrics", get(handlers::metrics))
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .route_layer(from_fn(middleware::track_metrics))
        .layer(CompressionLayer::new())
        .layer(RequestBodyLimitLayer::new(settings.max_body_bytes))
        .layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, settings.request_timeout))
        .layer(cors)
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &axum::extract::Request| {
                    let request_id = req.headers().get(REQUEST_ID).and_then(|v| v.to_str().ok()).unwrap_or("-");
                    tracing::info_span!("http", method = %req.method(), uri = %req.uri().path(), request_id)
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(PropagateRequestIdLayer::new(REQUEST_ID)) // echo x-request-id back to the client
        .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid)) // generate one if missing
        .layer(SetSensitiveRequestHeadersLayer::new([header::AUTHORIZATION, HeaderName::from_static("x-api-key")]))
        .layer(CatchPanicLayer::new()) // a panic becomes a 500, not a dropped connection
        .with_state(state)
}
