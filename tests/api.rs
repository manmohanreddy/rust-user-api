//! HTTP-level integration tests. The full router (middleware, auth, validation, errors) runs
//! in-process against an in-memory repository — no network, no DB.
//! C# analogy: `WebApplicationFactory<Program>` + `HttpClient` tests with a fake repository.

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use rust_user_api::{
    api,
    config::{LogFormat, Settings},
    repository::{InMemoryUserRepository, UserRepository},
    service::UserService,
    state::AppState,
};
use serde_json::{Value, json};
use tower::ServiceExt; // for `oneshot`

const KEY: &str = "test-key-0123456789abcdef";

pub fn settings() -> Settings {
    Settings {
        host: "127.0.0.1".into(),
        port: 0,
        log_format: LogFormat::Pretty,
        mongo_uri: "mongodb://unused".into(),
        mongo_db: "unused".into(),
        mongo_max_pool_size: 1,
        mongo_connect_timeout: Duration::from_secs(1),
        api_keys: vec![KEY.into()],
        request_timeout: Duration::from_secs(5),
        max_body_bytes: 16 * 1024,
        cors_allowed_origins: vec![],
    }
}

pub fn app_with(repo: Arc<dyn UserRepository>) -> Router {
    api::router(AppState {
        settings: Arc::new(settings()),
        users: UserService::new(repo),
        metrics: None,
    })
}

fn app() -> Router {
    app_with(Arc::new(InMemoryUserRepository::new()))
}

pub fn user_body(email: &str) -> Value {
    json!({
        "name": "Ada Lovelace",
        "email": email,
        "phone": "+44 20 1234 5678",
        "address": { "street": "1 Main St", "city": "London", "state": "", "postal_code": "NW1 6XE", "country": "UK" }
    })
}

pub async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    extra: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-api-key", KEY);
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json, headers)
}

#[tokio::test]
async fn full_crud_flow() {
    let app = app();

    // Create
    let (s, created, h) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(user_body("ada@example.com")),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(h[header::LOCATION], format!("/api/v1/users/{id}"));
    assert_eq!(h[header::ETAG], "\"1\"");
    assert!(h.contains_key("x-request-id"));

    // Get
    let (s, got, _) = call(&app, "GET", &format!("/api/v1/users/{id}"), None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(got["email"], "ada@example.com");

    // List + search
    let (s, list, _) = call(
        &app,
        "GET",
        "/api/v1/users?search=ada&page_size=10",
        None,
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(list["total_items"], 1);

    // Update with correct version
    let mut body = user_body("ada@example.com");
    body["name"] = json!("Augusta Ada King");
    let (s, updated, h) = call(
        &app,
        "PUT",
        &format!("/api/v1/users/{id}"),
        Some(body.clone()),
        &[("if-match", "\"1\"")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(updated["name"], "Augusta Ada King");
    assert_eq!(h[header::ETAG], "\"2\"");

    // Update with stale version -> 412
    let (s, _, _) = call(
        &app,
        "PUT",
        &format!("/api/v1/users/{id}"),
        Some(body),
        &[("if-match", "\"1\"")],
    )
    .await;
    assert_eq!(s, StatusCode::PRECONDITION_FAILED);

    // Delete, then 404
    let (s, _, _) = call(&app, "DELETE", &format!("/api/v1/users/{id}"), None, &[]).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, problem, h) = call(&app, "GET", &format!("/api/v1/users/{id}"), None, &[]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(h[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(problem["status"], 404);
}

#[tokio::test]
async fn rejects_missing_or_wrong_api_key() {
    let app = app();
    let req = Request::get("/api/v1/users").body(Body::empty()).unwrap();
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let req = Request::get("/api/v1/users")
        .header("x-api-key", "wrong-key-wrong-key")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn health_and_swagger_are_public() {
    let app = app();
    for uri in ["/health/live", "/health/ready", "/api-docs/openapi.json"] {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn validation_errors_are_field_level() {
    let app = app();
    let mut body = user_body("not-an-email");
    body["phone"] = json!("call me");
    body["address"]["city"] = json!("");

    let (s, problem, _) = call(&app, "POST", "/api/v1/users", Some(body), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let errors = problem["errors"].as_object().unwrap();
    assert!(errors.contains_key("email"));
    assert!(errors.contains_key("phone"));
    assert!(errors.contains_key("address.city"));
}

#[tokio::test]
async fn duplicate_email_is_conflict() {
    let app = app();
    call(
        &app,
        "POST",
        "/api/v1/users",
        Some(user_body("dup@example.com")),
        &[],
    )
    .await;
    let (s, _, _) = call(
        &app,
        "POST",
        "/api/v1/users",
        Some(user_body("DUP@example.com")),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn unknown_fields_and_bad_ids_are_rejected() {
    let app = app();
    let mut body = user_body("x@example.com");
    body["is_admin"] = json!(true); // mass-assignment attempt
    let (s, _, _) = call(&app, "POST", "/api/v1/users", Some(body), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, _, _) = call(&app, "GET", "/api/v1/users/not-an-id", None, &[]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
