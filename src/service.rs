//! Application/business layer: validation, normalization, rules.
//! Handlers stay thin (HTTP only); repository stays dumb (storage only).
//! C# analogy: `UserService : IUserService` in the Application project.

use std::sync::Arc;

use validator::Validate;

use crate::{
    api::dto::{UpsertUserRequest, UserListParams},
    domain::{NewUser, User, UserQuery},
    error::{AppError, AppResult},
    repository::UserRepository,
};

pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;

/// `Arc<dyn Trait>` = shared pointer to "some implementation" (like injecting `IUserRepository`).
#[derive(Clone)]
pub struct UserService {
    repo: Arc<dyn UserRepository>,
}

pub struct Page {
    pub items: Vec<User>,
    pub page: u64,
    pub page_size: i64,
    pub total: u64,
}

impl UserService {
    pub fn new(repo: Arc<dyn UserRepository>) -> Self {
        Self { repo }
    }

    pub async fn create(&self, req: UpsertUserRequest) -> AppResult<User> {
        let new_user = Self::validate_and_normalize(req)?;
        let user = self.repo.insert(new_user).await?;
        tracing::info!(user_id = %user.id, "user created"); // log ids, never PII (email/phone)
        Ok(user)
    }

    pub async fn list(&self, params: UserListParams) -> AppResult<Page> {
        let page = params.page.unwrap_or(1).max(1);
        let page_size = params
            .page_size
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let query = UserQuery {
            search: params.search.filter(|s| !s.trim().is_empty()),
            skip: (page - 1).saturating_mul(page_size as u64),
            limit: page_size,
        };
        if query.search.as_ref().is_some_and(|s| s.len() > 100) {
            return Err(AppError::BadRequest(
                "search must be at most 100 characters".into(),
            ));
        }
        let (items, total) = self.repo.find(&query).await?;
        Ok(Page {
            items,
            page,
            page_size,
            total,
        })
    }

    pub async fn get(&self, id: &str) -> AppResult<User> {
        self.repo.get(id).await?.ok_or_else(|| not_found(id))
    }

    pub async fn update(
        &self,
        id: &str,
        req: UpsertUserRequest,
        expected_version: Option<i64>,
    ) -> AppResult<User> {
        let new_user = Self::validate_and_normalize(req)?;
        let user = self
            .repo
            .replace(id, new_user, expected_version)
            .await?
            .ok_or_else(|| not_found(id))?;
        tracing::info!(user_id = %user.id, version = user.version, "user updated");
        Ok(user)
    }

    pub async fn delete(&self, id: &str) -> AppResult<()> {
        if !self.repo.delete(id).await? {
            return Err(not_found(id));
        }
        tracing::info!(user_id = %id, "user deleted");
        Ok(())
    }

    pub async fn ready(&self) -> AppResult<()> {
        self.repo.ping().await
    }

    /// Normalize first (trim, lowercase), then validate the cleaned values.
    fn validate_and_normalize(req: UpsertUserRequest) -> AppResult<NewUser> {
        let req = UpsertUserRequest {
            name: req.name.trim().to_string(),
            email: req.email.trim().to_lowercase(),
            phone: req.phone.trim().to_string(),
            address: req.address.normalized(),
        };
        req.validate()?;
        Ok(NewUser {
            name: req.name,
            email: req.email,
            phone: req.phone,
            address: req.address,
        })
    }
}

fn not_found(id: &str) -> AppError {
    AppError::NotFound(format!("user '{id}' not found"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{domain::Address, repository::InMemoryUserRepository};

    fn service() -> UserService {
        UserService::new(Arc::new(InMemoryUserRepository::new()))
    }

    fn req(email: &str) -> UpsertUserRequest {
        UpsertUserRequest {
            name: "  Ada Lovelace ".into(),
            email: email.into(),
            phone: "+44 20 1234 5678".into(),
            address: Address {
                street: "1 Main St".into(),
                city: "London".into(),
                state: "".into(),
                postal_code: "nw1 6xe".into(),
                country: "UK".into(),
            },
        }
    }

    #[tokio::test]
    async fn create_normalizes_input() {
        let user = service().create(req(" ADA@Example.com ")).await.unwrap();
        assert_eq!(user.name, "Ada Lovelace");
        assert_eq!(user.email, "ada@example.com");
        assert_eq!(user.address.postal_code, "NW1 6XE");
        assert_eq!(user.version, 1);
    }

    #[tokio::test]
    async fn create_rejects_duplicate_email() {
        let svc = service();
        svc.create(req("a@example.com")).await.unwrap();
        let err = svc.create(req("A@example.com")).await.unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)));
    }

    #[tokio::test]
    async fn create_rejects_invalid_input() {
        let mut bad = req("not-an-email");
        bad.phone = "abc".into();
        let err = service().create(bad).await.unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));
    }

    #[tokio::test]
    async fn update_with_stale_version_fails() {
        let svc = service();
        let u = svc.create(req("v@example.com")).await.unwrap();
        svc.update(&u.id, req("v@example.com"), Some(1))
            .await
            .unwrap(); // now version 2
        let err = svc
            .update(&u.id, req("v@example.com"), Some(1))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::PreconditionFailed(_)));
    }

    #[tokio::test]
    async fn list_clamps_page_size() {
        let page = service()
            .list(UserListParams {
                page: Some(0),
                page_size: Some(10_000),
                search: None,
            })
            .await
            .unwrap();
        assert_eq!(page.page, 1);
        assert_eq!(page.page_size, MAX_PAGE_SIZE);
    }
}
