//! Central error type -> RFC 7807 Problem Details (`application/problem+json`).
//! C# analogy: `ProblemDetails` / `ValidationProblemDetails` + exception-handling middleware.
//! Difference: Rust has no exceptions — errors are values; `?` propagates them up.

use std::collections::BTreeMap;

use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    BadRequest(String),

    #[error("{0}")]
    Conflict(String),

    /// Optimistic concurrency failure (stale `If-Match` version).
    #[error("{0}")]
    PreconditionFailed(String),

    #[error("missing or invalid API key")]
    Unauthorized,

    #[error("validation failed")]
    Validation(#[from] validator::ValidationErrors),

    /// Request couldn't be parsed (bad JSON, wrong content type, bad query string).
    #[error("{detail}")]
    Rejection { status: StatusCode, detail: String },

    /// Anything unexpected. The message is logged, never sent to the client.
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<axum::extract::rejection::JsonRejection> for AppError {
    fn from(r: axum::extract::rejection::JsonRejection) -> Self {
        AppError::Rejection {
            status: r.status(),
            detail: r.body_text(),
        }
    }
}

impl From<axum::extract::rejection::QueryRejection> for AppError {
    fn from(r: axum::extract::rejection::QueryRejection) -> Self {
        AppError::Rejection {
            status: r.status(),
            detail: r.body_text(),
        }
    }
}

impl From<mongodb::error::Error> for AppError {
    fn from(e: mongodb::error::Error) -> Self {
        AppError::Internal(e.to_string())
    }
}

/// RFC 7807 problem response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProblemDetails {
    /// URI identifying the problem type
    #[serde(rename = "type")]
    #[schema(example = "about:blank")]
    pub kind: String,
    #[schema(example = "Not Found")]
    pub title: String,
    #[schema(example = 404)]
    pub status: u16,
    #[schema(example = "user '665f1c2e8b3e4a1d2c9b7a10' not found")]
    pub detail: String,
    /// Field -> messages (only for validation errors)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<BTreeMap<String, Vec<String>>>,
}

impl AppError {
    fn status(&self) -> StatusCode {
        match self {
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::PreconditionFailed(_) => StatusCode::PRECONDITION_FAILED,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            AppError::Rejection { status, .. } => *status,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();

        let (detail, errors) = match &self {
            AppError::Internal(msg) => {
                tracing::error!(error = %msg, "unhandled internal error");
                ("an unexpected error occurred".to_string(), None)
            }
            AppError::Validation(e) => (
                "one or more fields are invalid".to_string(),
                Some(flatten(e)),
            ),
            other => (other.to_string(), None),
        };

        let body = ProblemDetails {
            kind: "about:blank".into(),
            title: status.canonical_reason().unwrap_or("Error").into(),
            status: status.as_u16(),
            detail,
            errors,
        };

        let mut res = (status, Json(body)).into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/problem+json"),
        );
        if status == StatusCode::UNAUTHORIZED {
            res.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("ApiKey"),
            );
        }
        res
    }
}

/// Turn nested validator errors into `{"address.city": ["length"], "email": ["email"]}`.
fn flatten(errors: &validator::ValidationErrors) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    walk(errors, "", &mut out);
    out
}

fn walk(
    errors: &validator::ValidationErrors,
    prefix: &str,
    out: &mut BTreeMap<String, Vec<String>>,
) {
    use validator::ValidationErrorsKind as K;
    for (field, kind) in errors.errors() {
        let key = if prefix.is_empty() {
            field.to_string()
        } else {
            format!("{prefix}.{field}")
        };
        match kind {
            K::Field(list) => {
                let msgs = list
                    .iter()
                    .map(|e| {
                        e.message
                            .as_ref()
                            .map(|m| m.to_string())
                            .unwrap_or_else(|| e.code.to_string())
                    })
                    .collect();
                out.insert(key, msgs);
            }
            K::Struct(inner) => walk(inner, &key, out),
            K::List(items) => {
                for (i, inner) in items {
                    walk(inner, &format!("{key}[{i}]"), out);
                }
            }
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
