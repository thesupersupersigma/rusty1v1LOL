# rusty1v1LOL's server as a container image, for Coolify's Docker Compose resource (docs/port/deploy.md).
# Only the server is built (no Bevy). The image holds nothing from the original game: the web build comes in as a
# read-only bind mount on /srv/web, the game data (data/original, made by tools/gen-data.sh) as a read-only mount on
# /app/data, and the backend's database lives in /data (a bind mount or volume). Build context: the repo's root.
FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY . .
# The target cache outlives the sources: cargo judges by file times, and a checkout's sources can be older than the
# cache's last build (another checkout built it later), which ships a stale server. Touching ours rebuilds our crates.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    find crates tools -name '*.rs' -exec touch {} + \
    && cargo build --release --locked -p rusty1v1-server \
    && cp target/release/rusty1v1-server /usr/local/bin/

FROM debian:bookworm-slim
# curl for the health check only.
RUN apt-get update && apt-get install -y --no-install-recommends curl && rm -rf /var/lib/apt/lists/*
# uid 1000 owns the host folders the compose file mounts (thesupersupersigma on tsss-server).
RUN useradd --uid 1000 --create-home rusty1v1 && mkdir /data && chown rusty1v1 /data
WORKDIR /app
COPY --from=build /usr/local/bin/rusty1v1-server /app/
USER rusty1v1
# The game data: mount it here read-only (deploy/docker-compose.yml); without it the server stops at start and says so.
ENV RUSTY1V1_BIND=0.0.0.0:9800 \
    RUSTY1V1_DATA=/app/data \
    RUSTY1V1_WEB_ROOT=/srv/web
# TCP: the web build, the game's WebSocket and the API. UDP: QUIC, only with RUSTY1V1_UDP_BIND / --udp-bind (a
# self-hosted server, docs/port/selfhost.md); declaring it publishes nothing, so Coolify's app is unchanged.
EXPOSE 9800/tcp 9800/udp
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:9800/healthz || exit 1
# SIGTERM (docker stop, a Coolify redeploy) stops the server cleanly.
ENTRYPOINT ["/app/rusty1v1-server"]
