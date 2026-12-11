//! Library crate: everything except process startup lives here so integration tests can build the app.
//! C# analogy: putting the app in a class library so `WebApplicationFactory<T>` can host it in tests.

#![forbid(unsafe_code)]

pub mod api;
pub mod config;
pub mod domain;
pub mod error;
pub mod repository;
pub mod service;
pub mod state;
pub mod telemetry;
