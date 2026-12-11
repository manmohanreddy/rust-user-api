# syntax=docker/dockerfile:1

# ---------- Build stage ----------
FROM rust:1-bookworm AS builder
WORKDIR /app

# Cache dependencies: build a dummy main first so `cargo build` of deps is a cached layer.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && echo "" > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src
# touch so cargo rebuilds our crate (not deps)
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# ---------- Runtime stage ----------
# distroless: no shell, no package manager, runs as non-root -> small attack surface
FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /app/target/release/rust-user-api /app/rust-user-api

ENV APP_HOST=0.0.0.0 \
    APP_PORT=8080 \
    LOG_FORMAT=json

EXPOSE 8080
USER nonroot:nonroot
ENTRYPOINT ["/app/rust-user-api"]
