//! MongoDB implementation of `UserRepository`.
//! Has its own persistence model (`UserDocument`) so DB shape and domain shape can evolve separately.

use async_trait::async_trait;
use futures::TryStreamExt;
use mongodb::{
    Client, Collection, Database, IndexModel,
    bson::{self, Document, doc, oid::ObjectId},
    error::{ErrorKind, WriteFailure},
    options::{ClientOptions, IndexOptions, ReturnDocument},
};
use serde::{Deserialize, Serialize};

use super::UserRepository;
use crate::{
    config::Settings,
    domain::{Address, NewUser, User, UserQuery},
    error::{AppError, AppResult},
};

const COLLECTION: &str = "users";

#[derive(Debug, Serialize, Deserialize)]
struct UserDocument {
    #[serde(rename = "_id")]
    id: ObjectId,
    name: String,
    email: String,
    phone: String,
    address: Address,
    created_at: bson::DateTime,
    updated_at: bson::DateTime,
    version: i64,
}

impl From<UserDocument> for User {
    fn from(d: UserDocument) -> Self {
        User {
            id: d.id.to_hex(),
            name: d.name,
            email: d.email,
            phone: d.phone,
            address: d.address,
            created_at: d.created_at.to_chrono(),
            updated_at: d.updated_at.to_chrono(),
            version: d.version,
        }
    }
}

#[derive(Clone)]
pub struct MongoUserRepository {
    db: Database,
    coll: Collection<UserDocument>,
}

impl MongoUserRepository {
    /// Build the client with pool/timeouts from config and make sure indexes exist.
    pub async fn connect(settings: &Settings) -> AppResult<Self> {
        let mut opts = ClientOptions::parse(&settings.mongo_uri).await?;
        opts.app_name = Some("rust-user-api".into());
        opts.max_pool_size = Some(settings.mongo_max_pool_size);
        opts.connect_timeout = Some(settings.mongo_connect_timeout);
        opts.server_selection_timeout = Some(settings.mongo_connect_timeout);

        let client = Client::with_options(opts)?;
        let repo = Self::new(client.database(&settings.mongo_db));
        repo.ping().await?; // fail fast if DB unreachable
        repo.ensure_indexes().await?;
        Ok(repo)
    }

    pub fn new(db: Database) -> Self {
        let coll = db.collection::<UserDocument>(COLLECTION);
        Self { db, coll }
    }

    pub async fn ensure_indexes(&self) -> AppResult<()> {
        let indexes = vec![
            IndexModel::builder()
                .keys(doc! { "email": 1 })
                .options(
                    IndexOptions::builder()
                        .unique(true)
                        .name("ux_email".to_string())
                        .build(),
                )
                .build(),
            IndexModel::builder()
                .keys(doc! { "created_at": -1 })
                .options(
                    IndexOptions::builder()
                        .name("ix_created_at".to_string())
                        .build(),
                )
                .build(),
        ];
        self.coll.create_indexes(indexes).await?;
        Ok(())
    }

    fn filter(query: &UserQuery) -> Document {
        match query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => doc! {},
            Some(term) => {
                // Escape user input before putting it in a regex (prevents regex injection / ReDoS).
                let pattern = regex_escape(term);
                doc! { "$or": [
                    { "name":  { "$regex": &pattern, "$options": "i" } },
                    { "email": { "$regex": &pattern, "$options": "i" } },
                ]}
            }
        }
    }
}

#[async_trait]
impl UserRepository for MongoUserRepository {
    async fn insert(&self, u: NewUser) -> AppResult<User> {
        let now = bson::DateTime::now();
        let document = UserDocument {
            id: ObjectId::new(),
            name: u.name,
            email: u.email,
            phone: u.phone,
            address: u.address,
            created_at: now,
            updated_at: now,
            version: 1,
        };
        self.coll
            .insert_one(&document)
            .await
            .map_err(map_write_error)?;
        Ok(document.into())
    }

    async fn find(&self, query: &UserQuery) -> AppResult<(Vec<User>, u64)> {
        let filter = Self::filter(query);
        let docs: Vec<UserDocument> = self
            .coll
            .find(filter.clone())
            .sort(doc! { "created_at": -1, "_id": -1 })
            .skip(query.skip)
            .limit(query.limit)
            .await?
            .try_collect() // async stream -> Vec (like ToListAsync())
            .await?;
        let total = self.coll.count_documents(filter).await?;
        Ok((docs.into_iter().map(User::from).collect(), total))
    }

    async fn get(&self, id: &str) -> AppResult<Option<User>> {
        let Some(oid) = parse_id(id) else {
            return Ok(None);
        };
        Ok(self
            .coll
            .find_one(doc! { "_id": oid })
            .await?
            .map(User::from))
    }

    async fn replace(
        &self,
        id: &str,
        u: NewUser,
        expected_version: Option<i64>,
    ) -> AppResult<Option<User>> {
        let Some(oid) = parse_id(id) else {
            return Ok(None);
        };

        let mut filter = doc! { "_id": oid };
        if let Some(v) = expected_version {
            filter.insert("version", v);
        }
        let address = bson::to_bson(&u.address).map_err(|e| AppError::Internal(e.to_string()))?;

        let updated = self
            .coll
            .find_one_and_update(
                filter,
                doc! {
                    "$set": {
                        "name": u.name,
                        "email": u.email,
                        "phone": u.phone,
                        "address": address,
                        "updated_at": bson::DateTime::now(),
                    },
                    "$inc": { "version": 1_i64 },
                },
            )
            .return_document(ReturnDocument::After)
            .await
            .map_err(map_write_error)?;

        match updated {
            Some(d) => Ok(Some(d.into())),
            // Nothing matched: either the id doesn't exist or the version was stale.
            None if expected_version.is_some()
                && self.coll.find_one(doc! { "_id": oid }).await?.is_some() =>
            {
                Err(AppError::PreconditionFailed(
                    "the user was modified by someone else; reload and retry".into(),
                ))
            }
            None => Ok(None),
        }
    }

    async fn delete(&self, id: &str) -> AppResult<bool> {
        let Some(oid) = parse_id(id) else {
            return Ok(false);
        };
        Ok(self
            .coll
            .delete_one(doc! { "_id": oid })
            .await?
            .deleted_count
            > 0)
    }

    async fn ping(&self) -> AppResult<()> {
        self.db.run_command(doc! { "ping": 1 }).await?;
        Ok(())
    }
}

fn parse_id(id: &str) -> Option<ObjectId> {
    ObjectId::parse_str(id).ok()
}

/// Duplicate key (11000) -> 409 Conflict.
fn map_write_error(e: mongodb::error::Error) -> AppError {
    let code = match e.kind.as_ref() {
        ErrorKind::Write(WriteFailure::WriteError(we)) => Some(we.code),
        ErrorKind::Command(ce) => Some(ce.code),
        _ => None,
    };
    if code == Some(11000) {
        AppError::Conflict("a user with this email already exists".into())
    } else {
        e.into()
    }
}

fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
