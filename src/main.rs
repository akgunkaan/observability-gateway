use axum::{http::StatusCode, response::IntoResponse, routing::get, Router};
use chrono::Utc;
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use opentelemetry::global;
use opentelemetry_jaeger::Propagator;
use rand::Rng;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tracing::{info, instrument, span, warn, Level, Span};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Registry};
use uuid::Uuid;

// --- Observability Setup ---

/// Initializes the tracing system with Jaeger for distributed tracing and a JSON logger for structured logs.
///
/// This function sets up three layers:
/// 1. An OpenTelemetry layer to export traces to a Jaeger agent (expected on localhost:6831).
/// 2. A JSON formatting layer for structured, machine-readable logs printed to stdout.
/// 3. An environment filter to control log/trace verbosity (e.g., `RUST_LOG=info,rog=trace`).
fn init_tracing() {
    // 1. Propagator for consistent trace IDs across services.
    global::set_text_map_propagator(Propagator::new());

    // 2. Jaeger pipeline for exporting traces.
    let jaeger_agent_endpoint = "localhost:6831";
    let jaeger_tracer = opentelemetry_jaeger::new_agent_pipeline()
        .with_service_name("rust-observability-gateway")
        .with_endpoint(jaeger_agent_endpoint)
        .install_batch(opentelemetry::runtime::Tokio)
        .expect("Failed to install Jaeger tracer");

    // 3. OpenTelemetry layer that connects `tracing` spans to the Jaeger pipeline.
    let telemetry_layer = tracing_opentelemetry::layer().with_tracer(jaeger_tracer);

    // 4. JSON logging layer for structured logs.
    let fmt_layer = tracing_subscriber::fmt::layer()
        .json() // Output logs in JSON format
        .with_current_span(true)
        .with_span_list(true);

    // 5. Environment filter to control verbosity.
    // Example: `RUST_LOG=info,rust_observability_gateway=trace`
    let filter_layer = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("info"))
        .unwrap();
    
    // 6. Layered subscriber registry.
    Registry::default()
        .with(filter_layer)
        .with(telemetry_layer)
        .with(fmt_layer)
        .init();
}

/// Initializes the metrics system with a Prometheus exporter.
/// Returns a `PrometheusHandle` that can be used to render the metrics.
fn init_metrics() -> PrometheusHandle {
    PrometheusBuilder::new()
        .install_recorder()
        .expect("Failed to install Prometheus recorder")
}

// --- Web Handlers ---

/// Renders the current state of all metrics in the Prometheus exposition format.
async fn metrics_handler(prometheus_handle: axum::extract::State<PrometheusHandle>) -> String {
    prometheus_handle.render()
}

/// The main entry point for simulating a job request.
/// This function creates a root span and delegates the work to an async worker task.
#[instrument(
    name = "http_request_handler",
    skip_all,
    fields(
        trace_id, // This will be populated by the instrument macro
        request_id = %Uuid::new_v4(),
    )
)]
async fn root_handler() -> impl IntoResponse {
    let job_id = Uuid::new_v4();
    let worker_id = format!("worker-{}", rand::thread_rng().gen_range(1..=5));

    info!(job_id = %job_id, worker_id, "Received new job request, assigning to worker");

    // Metric: Increment the total number of requests received.
    metrics::counter!("rog_requests_total").increment(1);

    // Spawn a new async task to handle the job.
    // The `tracing` context (including trace_id) is automatically propagated
    // to the spawned task thanks to the `instrument` macro and Tokio's integration.
    let job_result = tokio::spawn(handle_job(worker_id.clone(), job_id)).await;

    match job_result {
        Ok(Ok(_)) => (StatusCode::OK, "Job completed successfully".to_string()),
        Ok(Err(msg)) => {
            (StatusCode::INTERNAL_SERVER_ERROR, format!("Job failed: {}", msg))
        },
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error: Job task panicked".to_string(),
        ),
    }
}

// --- Worker Logic ---

/// Simulates a worker processing a job.
/// This function runs inside its own span, which is a child of the parent request span.
#[instrument(
    name = "job_execution",
    skip_all,
    fields(
        worker_id,
        job_id,
        // The parent span's context is automatically attached.
    )
)]
async fn handle_job(worker_id: String, job_id: Uuid) -> Result<(), String> {
    info!("Job processing started.");
    
    // Metric: Track the number of jobs currently in progress for this worker.
    metrics::gauge!("rog_jobs_in_progress", "worker" => worker_id.clone()).increment(1.0);

    let start_time = Instant::now();

    // Simulate work with a random delay.
    let delay_ms = rand::thread_rng().gen_range(50..=500);
    tokio::time::sleep(Duration::from_millis(delay_ms)).await;

    // Simulate a chance of failure.
    if rand::thread_rng().gen_bool(0.1) { // 10% chance of failure
        let error_message = "Failed due to a simulated random error.".to_string();
        warn!(duration_ms = start_time.elapsed().as_millis(), reason = error_message, "Job processing failed.");
        
        // Metrics for failure
        metrics::counter!("rog_jobs_completed_total", "status" => "failure", "worker" => worker_id.clone()).increment(1);
        metrics::gauge!("rog_jobs_in_progress", "worker" => worker_id.clone()).decrement(1.0);
        
        Err(error_message)

    } else {
        let duration = start_time.elapsed();
        info!(duration_ms = duration.as_millis(), "Job processing completed successfully.");

        // Metrics for success
        metrics::histogram!("rog_job_duration_seconds", "worker" => worker_id.clone()).record(duration.as_secs_f64());
        metrics::counter!("rog_jobs_completed_total", "status" => "success", "worker" => worker_id.clone()).increment(1);
        metrics::gauge!("rog_jobs_in_progress", "worker" => worker_id.clone()).decrement(1.0);
        
        Ok(())
    }
}

// --- Main Application ---

#[tokio::main]
async fn main() {
    // Setup observability
    init_tracing();
    let prometheus_handle = init_metrics();
    
    // A span for the application's entire lifecycle.
    let app_span = span!(Level::INFO, "rust_observability_gateway_app");
    let _guard = app_span.enter();

    // Build the Axum router
    let app = Router::new()
        .route("/", get(root_handler))
        .route("/metrics", get(metrics_handler))
        .with_state(prometheus_handle);

    // Start the server
    let addr = SocketAddr::from(([127, 0, 0, 1], 8080));
    info!(listen_addr = %addr, "Server starting up");

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app.into_make_service())
        .await
        .unwrap();

    // Shutdown OpenTelemetry
    global::shutdown_tracer_provider();
}
