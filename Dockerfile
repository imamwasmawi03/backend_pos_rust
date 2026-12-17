# syntax=docker/dockerfile:1

# ==================== BUILDER ====================
FROM rust:1.96-trixie AS builder
WORKDIR /app

# Dependensi native untuk lettre/native-tls dan unduhan onnxruntime.
RUN apt-get update && apt-get install -y --no-install-recommends \
      pkg-config libssl-dev ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# Copy manifest lebih dulu agar cache layer dependency efisien.
COPY Cargo.toml Cargo.lock ./
COPY entity ./entity
COPY migration ./migration
COPY src ./src

# Build binary aplikasi + binary migrasi dari workspace.
RUN cargo build --release --workspace

# Artefak runtime (binary).
RUN mkdir -p /out \
    && cp target/release/backend_pos_rust /out/ \
    && cp target/release/migration /out/

# Library onnxruntime hasil fitur `copy-dylibs` (dibutuhkan fitur face recognition).
RUN (cp target/release/libonnxruntime.so* /out/ 2>/dev/null || true) \
    && (cp target/release/deps/libonnxruntime.so* /out/ 2>/dev/null || true)

# ==================== RUNTIME ====================
FROM debian:trixie-slim AS runtime
WORKDIR /app

# ca-certificates: HTTPS (SMTP/webhook), libssl3: native-tls,
# postgresql-client-19: pg_dump kompatibel PostgreSQL 19, libgomp1: onnxruntime.
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates libssl3 tzdata libgomp1 curl gnupg \
    && install -d /usr/share/postgresql-common/pgdg \
    && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc \
       -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc \
    && . /etc/os-release \
    && echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt ${VERSION_CODENAME}-pgdg main" \
       > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update && apt-get install -y --no-install-recommends postgresql-client-19 \
    && apt-get purge -y curl gnupg \
    && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /out/ /app/
# Model ONNX & aset statis dilayani dari ./public (wajib ada saat startup).
COPY public ./public
# Template email Tera.
COPY email ./email

# Folder runtime yang biasanya di-mount volume.
RUN mkdir -p /app/public/uploads /app/src/storage/logs /app/storage/backups/database

# Library onnxruntime berada di /app.
ENV LD_LIBRARY_PATH=/app

EXPOSE 3030
CMD ["./backend_pos_rust"]