# Build:  docker build -f deploy/Dockerfile -t prime-server .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p prime-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates sqlite3 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/prime-server /usr/local/bin/prime-server
LABEL org.opencontainers.image.title=primeprojects24-server
ENV DATA_DIR=/data BIND_ADDR=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
CMD ["prime-server"]
