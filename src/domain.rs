//! Domain model — pure Rust, no MongoDB or HTTP types.
//! C# analogy: the Domain project in Clean Architecture.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: Address,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Incremented on every update — used for optimistic concurrency (like EF `[ConcurrencyCheck]`).
    pub version: i64,
}

/// Data needed to create or fully replace a user (already validated + normalized).
#[derive(Debug, Clone)]
pub struct NewUser {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: Address,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Validate, ToSchema)]
pub struct Address {
    #[validate(length(min = 1, max = 200, message = "must be 1-200 characters"))]
    #[schema(example = "221B Baker Street")]
    pub street: String,
    #[validate(length(min = 1, max = 100, message = "must be 1-100 characters"))]
    #[schema(example = "London")]
    pub city: String,
    #[validate(length(max = 100, message = "must be at most 100 characters"))]
    #[serde(default)]
    #[schema(example = "Greater London")]
    pub state: String,
    #[validate(length(min = 1, max = 20, message = "must be 1-20 characters"))]
    #[schema(example = "NW1 6XE")]
    pub postal_code: String,
    #[validate(length(min = 2, max = 100, message = "must be 2-100 characters"))]
    #[schema(example = "UK")]
    pub country: String,
}

impl Address {
    pub fn normalized(self) -> Self {
        Self {
            street: self.street.trim().to_string(),
            city: self.city.trim().to_string(),
            state: self.state.trim().to_string(),
            postal_code: self.postal_code.trim().to_uppercase(),
            country: self.country.trim().to_string(),
        }
    }
}

/// Filter + paging for list queries.
#[derive(Debug, Clone, Default)]
pub struct UserQuery {
    pub search: Option<String>,
    pub skip: u64,
    pub limit: i64,
}
