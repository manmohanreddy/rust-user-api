//! In-memory `UserRepository` — used by tests (no DB needed) and handy for local demos.
//! C# analogy: a fake repository or EF Core InMemory provider.

use std::{collections::HashMap, sync::RwLock};

use async_trait::async_trait;
use chrono::Utc;
use mongodb::bson::oid::ObjectId;

use super::UserRepository;
use crate::{
    domain::{NewUser, User, UserQuery},
    error::{AppError, AppResult},
};

#[derive(Default)]
pub struct InMemoryUserRepository {
    // RwLock = many readers OR one writer (like ReaderWriterLockSlim).
    users: RwLock<HashMap<String, User>>,
}

impl InMemoryUserRepository {
    pub fn new() -> Self {
        Self::default()
    }

    fn email_taken(map: &HashMap<String, User>, email: &str, except_id: Option<&str>) -> bool {
        map.values()
            .any(|u| u.email == email && Some(u.id.as_str()) != except_id)
    }
}

#[async_trait]
impl UserRepository for InMemoryUserRepository {
    async fn insert(&self, u: NewUser) -> AppResult<User> {
        let mut map = self.users.write().expect("lock poisoned");
        if Self::email_taken(&map, &u.email, None) {
            return Err(AppError::Conflict(
                "a user with this email already exists".into(),
            ));
        }
        let now = Utc::now();
        let user = User {
            id: ObjectId::new().to_hex(),
            name: u.name,
            email: u.email,
            phone: u.phone,
            address: u.address,
            created_at: now,
            updated_at: now,
            version: 1,
        };
        map.insert(user.id.clone(), user.clone());
        Ok(user)
    }

    async fn find(&self, q: &UserQuery) -> AppResult<(Vec<User>, u64)> {
        let map = self.users.read().expect("lock poisoned");
        let term = q
            .search
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let mut items: Vec<User> = map
            .values()
            .filter(|u| match &term {
                Some(t) => u.name.to_lowercase().contains(t) || u.email.contains(t),
                None => true,
            })
            .cloned()
            .collect();
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        let total = items.len() as u64;
        let page = items
            .into_iter()
            .skip(q.skip as usize)
            .take(q.limit as usize)
            .collect();
        Ok((page, total))
    }

    async fn get(&self, id: &str) -> AppResult<Option<User>> {
        Ok(self.users.read().expect("lock poisoned").get(id).cloned())
    }

    async fn replace(
        &self,
        id: &str,
        u: NewUser,
        expected_version: Option<i64>,
    ) -> AppResult<Option<User>> {
        let mut map = self.users.write().expect("lock poisoned");
        if Self::email_taken(&map, &u.email, Some(id)) {
            return Err(AppError::Conflict(
                "a user with this email already exists".into(),
            ));
        }
        let Some(existing) = map.get_mut(id) else {
            return Ok(None);
        };
        if let Some(v) = expected_version
            && v != existing.version
        {
            return Err(AppError::PreconditionFailed(
                "the user was modified by someone else; reload and retry".into(),
            ));
        }
        existing.name = u.name;
        existing.email = u.email;
        existing.phone = u.phone;
        existing.address = u.address;
        existing.updated_at = Utc::now();
        existing.version += 1;
        Ok(Some(existing.clone()))
    }

    async fn delete(&self, id: &str) -> AppResult<bool> {
        Ok(self
            .users
            .write()
            .expect("lock poisoned")
            .remove(id)
            .is_some())
    }

    async fn ping(&self) -> AppResult<()> {
        Ok(())
    }
}
