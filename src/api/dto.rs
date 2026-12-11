//! HTTP request/response contracts (DTOs). Separate from the domain so the API can be versioned.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::{Validate, ValidationError};

use crate::domain::{Address, User};

/// Body for POST (create) and PUT (full replace).
#[derive(Debug, Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpsertUserRequest {
    #[validate(length(min = 1, max = 100, message = "must be 1-100 characters"))]
    #[schema(example = "Sherlock Holmes")]
    pub name: String,

    #[validate(email(message = "must be a valid email address"), length(max = 254))]
    #[schema(example = "sherlock@example.com")]
    pub email: String,

    #[validate(custom(function = "validate_phone"))]
    #[schema(example = "+44 20 7224 3688")]
    pub phone: String,

    #[validate(nested)]
    pub address: Address,
}

/// Allows digits plus `+ - ( ) space`, 7-15 digits (E.164 max is 15).
fn validate_phone(phone: &str) -> Result<(), ValidationError> {
    let allowed = phone
        .chars()
        .all(|c| c.is_ascii_digit() || " +-()".contains(c));
    let digits = phone.chars().filter(char::is_ascii_digit).count();
    if allowed && (7..=15).contains(&digits) {
        Ok(())
    } else {
        Err(ValidationError::new("phone")
            .with_message("must contain 7-15 digits and only + - ( ) or spaces".into()))
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UserListParams {
    /// 1-based page number (default 1)
    pub page: Option<u64>,
    /// Items per page, 1-100 (default 20)
    pub page_size: Option<i64>,
    /// Case-insensitive match on name or email
    pub search: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserResponse {
    #[schema(example = "665f1c2e8b3e4a1d2c9b7a10")]
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: Address,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Send as `If-Match` on PUT for optimistic concurrency
    pub version: i64,
}

impl From<User> for UserResponse {
    fn from(u: User) -> Self {
        Self {
            id: u.id,
            name: u.name,
            email: u.email,
            phone: u.phone,
            address: u.address,
            created_at: u.created_at,
            updated_at: u.updated_at,
            version: u.version,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedUsersResponse {
    pub items: Vec<UserResponse>,
    pub page: u64,
    pub page_size: i64,
    pub total_items: u64,
    pub total_pages: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    #[schema(example = "ok")]
    pub status: &'static str,
}
