//! Process entry point. C# analogy: Program.cs — build host, register services, run.

use std::sync::Arc;

use metrics_exporter_prometheus::PrometheusBuilder;
use rust_user_api::{
    api, config::Settings, repository::MongoUserRepository, service::UserService, state::AppState,
    telemetry,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Arc::new(Settings::from_env()?);
    telemetry::init(settings.log_format);

    let metrics = PrometheusBuilder::new().install_recorder()?;

    // One Mongo client for the whole app (it is a connection pool) — same advice as in .NET.
    let repo = MongoUserRepository::connect(&settings).await?;
    tracing::info!(db = %settings.mongo_db, "connected to MongoDB");

    if settings.api_keys.is_empty() {
        tracing::warn!("API_KEYS is empty: authentication is DISABLED");
    }

    let state = AppState {
        settings: settings.clone(),
        users: UserService::new(Arc::new(repo)),
        metrics: Some(metrics),
    };
    let app = api::router(state);

    let addr = format!("{}:{}", settings.host, settings.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("listening on http://{addr}  (Swagger UI: http://{addr}/swagger-ui)");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    tracing::info!("shutdown complete");
    Ok(())
}

/// Finish in-flight requests on Ctrl+C or SIGTERM (what Kubernetes/Docker send on stop).
async fn shutdown_signal() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.ok() };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received, draining connections");
}
