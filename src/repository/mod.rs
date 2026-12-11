//! Repository abstraction. Handlers/services depend on the trait, not on MongoDB.
//! C# analogy: `IUserRepository` interface registered in DI; swap Mongo for an in-memory fake in tests.

mod in_memory;
mod mongo;

pub use in_memory::InMemoryUserRepository;
pub use mongo::MongoUserRepository;

use async_trait::async_trait;

use crate::{
    domain::{NewUser, User, UserQuery},
    error::AppResult,
};

/// `Send + Sync` = safe to share across threads (required because the server is multi-threaded).
#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn insert(&self, user: NewUser) -> AppResult<User>;
    async fn find(&self, query: &UserQuery) -> AppResult<(Vec<User>, u64)>;
    async fn get(&self, id: &str) -> AppResult<Option<User>>;
    /// Replace when `expected_version` matches. `Ok(None)` = not found.
    async fn replace(
        &self,
        id: &str,
        user: NewUser,
        expected_version: Option<i64>,
    ) -> AppResult<Option<User>>;
    /// `Ok(false)` = not found.
    async fn delete(&self, id: &str) -> AppResult<bool>;
    async fn ping(&self) -> AppResult<()>;
}
