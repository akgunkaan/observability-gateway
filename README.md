# Observability Gateway

This project was developed to demonstrate senior-level engineering competencies by integrating the **Three Pillars of Observability (Metrics, Logs, Traces)** in a modern Rust application.

The project is a simple web service that accepts requests, distributes them to asynchronous "worker" tasks, and makes every step of the process measurable and traceable. The primary goal is not just to write code, but to prove the ability to **deeply understand** the runtime behavior of the system we build.

**Tech Stack:**
- **Async Runtime:** `tokio`
- **Web Framework:** `axum`
- **Tracing & Logging:** `tracing`, `tracing-subscriber`, `opentelemetry`, `opentelemetry-jaeger`
- **Metrics:** `metrics`, `metrics-exporter-prometheus`

---

### 1. End-to-End Visibility with Distributed Tracing

In distributed systems, finding the root cause of a slow or failed request is challenging. Distributed tracing solves this by unifying the entire journey of a request within the system under a single `trace_id`.

**How It's Implemented:**
- A root **span** is automatically created for each incoming HTTP request using the `#[instrument]` macro.
- The **trace context** is automatically propagated to the new asynchronous task created with `tokio::spawn` to handle the request, thanks to `tracing`'s integration with `tokio`.
- As a result, in a tool like Jaeger, the relationship between the HTTP request (parent span) and the worker task processing it (child span) is clearly visible. This allows us to perform analyses like "the request spent 450ms in `worker-3`" in seconds.

**Example Jaeger Output:**
```
rust-observability-gateway:
  GET / ● --- trace_id: 1234abcd ...
    ├── http_request_handler (250ms)
    │   └── job_execution (245ms) // <-- This span is a child of the main request!
    ...
```

### 2. Structured Logging

`println!` or simple text logs are insufficient for analysis in large-scale systems. Emitting logs in a structured format like JSON makes them machine-readable and filterable.

**How It's Implemented:**
- All logs are written to the standard `stdout` stream in JSON format using the `fmt::layer().json()` layer from `tracing-subscriber`.
- Each log record contains critical context, such as `trace_id`, `span_name`, `job_id`, and `worker_id`.
- This enables powerful queries in a log aggregation tool like ELK, Splunk, or Loki, such as "show all logs for `job_id: 5678-efgh`" or "fetch all events where `status: failure`."

**Example JSON Log Output:**
```json
{
  "timestamp": "2025-12-01T10:00:05.123Z",
  "level": "INFO",
  "message": "Job processing completed successfully.",
  "target": "rust_observability_gateway",
  "fields": {
    "duration_ms": 275,
    "job_id": "5678-efgh-...",
    "worker_id": "worker-3"
  },
  "span": {
    "name": "job_execution",
    "trace_id": "1234abcd..."
  }
}
```

### 3. System Health Monitoring with Meaningful Metrics

Metrics provide real-time and historical data about the overall health and performance of the system.

**How It's Implemented:**
The application exports the following key metrics in Prometheus format via the `/metrics` endpoint:
- **`rog_requests_total` (Counter):** The total number of requests received by the system. Answers the question, "How busy is the system?"
- **`rog_jobs_completed_total` (Counter):** Tracks the number of successfully and unsuccessfully completed jobs with `status` and `worker` labels. Used to calculate error rates.
- **`rog_jobs_in_progress` (Gauge):** Shows how many jobs are currently running on each worker. Critical for identifying potential bottlenecks.
- **`rog_job_duration_seconds` (Histogram):** Measures the distribution of job processing times (latency). A fundamental metric for SLA tracking, answering questions like, "How slow are requests in the 99th percentile (p99)?"

When these metrics are visualized with a tool like Grafana, anomalies in the system (e.g., a sudden slowdown in one worker) can be instantly detected.

---

## 🚀 How to Run

### Prerequisites
- [Rust](https://www.rust-lang.org/tools/install)
- [Docker](https://www.docker.com/products/docker-desktop/)

### Step 1: Start Jaeger
Start a Jaeger instance as a Docker container to collect and visualize trace data.

```bash
docker run -d --name jaeger \
  -e COLLECTOR_ZIPKIN_HOST_PORT=:9411 \
  -p 6831:6831/udp \
  -p 16686:16686 \
  jaegertracing/all-in-one:latest
```

### Step 2: Run the ROG Application
In the project directory, start the application with `cargo run`. You can control the log level with the `RUST_LOG` environment variable.

```bash
# For info-level logging (recommended)
RUST_LOG=info,rust_observability_gateway=trace cargo run

# Or for more detailed debug logs
# RUST_LOG=trace cargo run
```
The server will start at `127.0.0.1:8080`.

### Step 3: Generate Load
Open a new terminal and send requests to the server using a tool like `curl` or `hey`. Each request will trigger a simulated job.

```bash
# To send a single request
curl http://127.0.0.1:8080/

# To send 5 requests per second for 10 seconds (requires `hey`)
# go install github.com/rakyll/hey@latest
hey -z 10s -q 5 http://127.0.0.1:8080/
```

---

## 🔬 How to Observe the System

### 1. Inspect the Logs
In the terminal where the application is running, you will see the structured JSON logs being printed. Each log contains the context of the request and the job.

### 2. View the Metrics
Open your browser to [http://localhost:8080/metrics](http://localhost:8080/metrics). You will see the instantaneous values of all metrics in the Prometheus exposition format.

### 3. Analyze the Traces
Open the Jaeger UI in your browser: [http://localhost:16686](http://localhost:16686)
- Select `rust-observability-gateway` from the **Service** dropdown menu.
- Click the **Find Traces** button.
- You will see a list of recent requests. Click on one to analyze the waterfall view, which shows the `http_request_handler` span and its child `job_execution` span. This view clearly reveals where time is being spent.
