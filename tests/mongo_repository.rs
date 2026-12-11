//! Repository tests against a REAL MongoDB. Ignored by default.
//! Run:  $env:MONGO_TEST_URI="mongodb://localhost:27017"; cargo test -- --ignored
//! Each run uses a throwaway database that is dropped at the end.

use mongodb::{Client, bson::oid::ObjectId};
use rust_user_api::{
    domain::{Address, NewUser, UserQuery},
    error::AppError,
    repository::{MongoUserRepository, UserRepository},
};

fn new_user(email: &str) -> NewUser {
    NewUser {
        name: "Grace Hopper".into(),
        email: email.into(),
        phone: "+1 555 123 4567".into(),
        address: Address {
            street: "1 Navy Way".into(),
            city: "Arlington".into(),
            state: "VA".into(),
            postal_code: "22202".into(),
            country: "US".into(),
        },
    }
}

#[tokio::test]
#[ignore = "needs MongoDB; set MONGO_TEST_URI"]
async fn mongo_crud_roundtrip() {
    let uri =
        std::env::var("MONGO_TEST_URI").unwrap_or_else(|_| "mongodb://localhost:27017".into());
    let client = Client::with_uri_str(&uri).await.unwrap();
    let db = client.database(&format!("user_api_test_{}", ObjectId::new().to_hex()));
    let repo = MongoUserRepository::new(db.clone());
    repo.ensure_indexes().await.unwrap();

    let created = repo.insert(new_user("grace@example.com")).await.unwrap();
    assert_eq!(created.version, 1);

    // unique index enforced
    let dup = repo
        .insert(new_user("grace@example.com"))
        .await
        .unwrap_err();
    assert!(matches!(dup, AppError::Conflict(_)));

    let fetched = repo.get(&created.id).await.unwrap().unwrap();
    assert_eq!(fetched.email, "grace@example.com");

    let (items, total) = repo
        .find(&UserQuery {
            search: Some("hop".into()),
            skip: 0,
            limit: 10,
        })
        .await
        .unwrap();
    assert_eq!((items.len(), total), (1, 1));

    // regex metacharacters are escaped, not interpreted
    let (_, total) = repo
        .find(&UserQuery {
            search: Some(".*".into()),
            skip: 0,
            limit: 10,
        })
        .await
        .unwrap();
    assert_eq!(total, 0);

    let updated = repo
        .replace(&created.id, new_user("grace@example.com"), Some(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.version, 2);
    let stale = repo
        .replace(&created.id, new_user("grace@example.com"), Some(1))
        .await
        .unwrap_err();
    assert!(matches!(stale, AppError::PreconditionFailed(_)));

    assert!(repo.delete(&created.id).await.unwrap());
    assert!(repo.get(&created.id).await.unwrap().is_none());

    db.drop().await.unwrap();
}
