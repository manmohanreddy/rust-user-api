//! Shared application state injected into handlers via `State<AppState>`.
//! C# analogy: services registered in the DI container. `Clone` is cheap (everything is Arc'd).

use std::sync::Arc;

use metrics_exporter_prometheus::PrometheusHandle;

use crate::{config::Settings, service::UserService};

#[derive(Clone)]
pub struct AppState {
    pub settings: Arc<Settings>,
    pub users: UserService,
    pub metrics: Option<PrometheusHandle>,
}
