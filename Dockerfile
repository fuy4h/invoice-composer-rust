# syntax=docker/dockerfile:1.7
# Stage 1: Build WASM Frontend (Leptos) + Native Rust Backend (Axum)
FROM rust:trixie AS builder

WORKDIR /app

# Cài target wasm32 và trunk để build Leptos frontend
RUN rustup target add wasm32-unknown-unknown \
    && cargo install trunk --locked

COPY Cargo.toml Cargo.loc[k] ./
COPY data ./data
COPY models ./models
COPY public ./public
COPY crates ./crates

# Build frontend WASM -> /app/dist (dùng BuildKit cache tăng tốc build lại)
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cd crates/invoice-web && trunk build --release

# Build backend binary -> copy ra ngoài cache mount để stage runner lấy được
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release -p invoice-server \
    && cp /app/target/release/invoice-server /app/invoice-server-bin

# Chạy unit tests cho core, storage, excel & ocr
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo test -p invoice-core -p invoice-storage -p invoice-excel -p invoice-ocr

# Stage 2: Runtime siêu nhẹ
FROM debian:trixie-slim AS runner

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 libstdc++6 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /app/invoice-server-bin /usr/local/bin/invoice-server
COPY --from=builder /app/dist /app/dist
COPY --from=builder /app/public /app/public
COPY --from=builder /app/models /app/models

RUN mkdir -p /app/data

ENV PORT=8000 \
    DB_PATH=/app/data/hoadon.db \
    MODELS_DIR=/app/models \
    DIST_DIR=/app/dist \
    PUBLIC_DIR=/app/public \
    RUST_LOG=info

EXPOSE 8000

CMD ["invoice-server"]
