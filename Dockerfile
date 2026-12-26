FROM rust:1.85-slim AS builder
WORKDIR /app
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY core core
COPY server server
RUN cargo build --release -p vibegram-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/vibegram-server /app/vibegram-server
COPY client/web-ui /app/client/web-ui
RUN mkdir -p /data /data/uploads
ENV RUST_LOG=info
ENV BIND_ADDR=0.0.0.0:8080
ENV DATABASE_URL=sqlite:///data/vibegram.db?mode=rwc
ENV UPLOAD_DIR=/data/uploads
ENV WEB_UI_DIR=/app/client/web-ui
ENV DEV_SHOW_CODES=false
EXPOSE 8080
CMD ["/app/vibegram-server"]
