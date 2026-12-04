FROM rust:1.99.0 AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p clams-ratesd

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home-dir /data --shell /usr/sbin/nologin rates \
    && mkdir -p /data \
    && chown rates:rates /data
COPY --from=build /src/target/release/clams-ratesd /usr/local/bin/clams-ratesd
USER rates
ENV RATESD_DATA_DIR=/data
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/clams-ratesd"]
