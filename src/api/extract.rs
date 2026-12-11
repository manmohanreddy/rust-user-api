//! Wrappers around Axum's `Json` / `Query` extractors so that parse failures
//! (malformed JSON, unknown fields, wrong types, bad query strings) are returned as
//! RFC 7807 ProblemDetails instead of Axum's default plain-text body.
//! C# analogy: customizing `ApiBehaviorOptions.InvalidModelStateResponseFactory`.

use axum::extract::{FromRequest, FromRequestParts};
use serde::Serialize;

use crate::error::AppError;

#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(AppError))]
pub struct Json<T>(pub T);

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(AppError))]
pub struct Query<T>(pub T);

// Allow `Json(value)` to also be used as a response.
impl<T: Serialize> axum::response::IntoResponse for Json<T> {
    fn into_response(self) -> axum::response::Response {
        axum::Json(self.0).into_response()
    }
}
