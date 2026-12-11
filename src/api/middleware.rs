//! Custom middleware. C# analogy: `app.Use(async (ctx, next) => ...)` / IMiddleware.

use std::time::Instant;

use axum::{
    extract::{MatchedPath, Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{error::AppError, state::AppState};

pub const API_KEY_HEADER: &str = "x-api-key";

/// API-key authentication for `/api/*`.
/// C# analogy: a custom `AuthenticationHandler` for an "ApiKey" scheme.
/// Swap for JWT/OIDC (e.g. `jsonwebtoken` crate + Azure AD/Okta JWKS) in a real IdP setup.
pub async fn require_api_key(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let keys = &state.settings.api_keys;
    if keys.is_empty() {
        return next.run(req).await; // auth disabled (dev)
    }

    let presented = req
        .headers()
        .get(API_KEY_HEADER)
        .and_then(|v| v.to_str().ok());
    match presented {
        Some(p)
            if keys
                .iter()
                .any(|k| constant_time_eq(k.as_bytes(), p.as_bytes())) =>
        {
            next.run(req).await
        }
        _ => AppError::Unauthorized.into_response(),
    }
}

/// Compare without early exit so response time doesn't leak how many chars matched.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// RED metrics (Rate, Errors, Duration) per route, exposed at /metrics for Prometheus.
pub async fn track_metrics(req: Request, next: Next) -> Response {
    let start = Instant::now();
    // Use the route template (/api/v1/users/{id}), not the raw path, to keep label cardinality low.
    let path = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| "unmatched".into());
    let method = req.method().to_string();

    let response = next.run(req).await;

    let status = response.status().as_u16().to_string();
    let labels = [("method", method), ("path", path), ("status", status)];
    metrics::counter!("http_requests_total", &labels).increment(1);
    metrics::histogram!("http_request_duration_seconds", &labels)
        .record(start.elapsed().as_secs_f64());
    response
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
