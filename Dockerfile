FROM rust:1.99-slim AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY vendor ./vendor
COPY src ./src
COPY static ./static
RUN cargo build --release --locked --bin vault

FROM debian:trixie-slim
RUN useradd --uid 10001 --create-home stock && mkdir /data && chown stock:stock /data
COPY --from=builder /build/target/release/vault /usr/local/bin/vault
ENV HOST=0.0.0.0 PORT=8765 STOCK_DATA=/data
USER stock
VOLUME /data
EXPOSE 8765
ENTRYPOINT ["vault"]
