# 后端镜像：Rust（axum + sqlx），多阶段构建
FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /src/target/release/ag-server /app/ag-server
# 策划数值 JSON 随镜像下发（也可挂载覆盖）
COPY config /app/config
ENV AG_BIND=0.0.0.0:8080 \
    AG_CONFIG_DIR=/app/config
EXPOSE 8080
ENTRYPOINT ["/app/ag-server"]
