# SAM Scheduler Server in a container (Intel or AMD, 64-bit). It takes the released server from GitHub and checks it against the
# release's own SHA256SUMS.txt. PostgreSQL runs beside it: compose.yaml starts both. docs/SERVER-SETUP.md, "With Docker".
FROM debian:13-slim AS release
ARG VERSION=0.5.7
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl zstd
WORKDIR /release
RUN set -eu; from=https://github.com/SamandSain/sam-scheduler/releases/download/v$VERSION; package=sam-server-$VERSION-linux-x86_64; \
    curl -fsSLO "$from/$package.tar.zst"; curl -fsSLO "$from/SHA256SUMS.txt"; \
    grep " [*]\{0,1\}$package.tar.zst\$" SHA256SUMS.txt | sha256sum -c -; tar --zstd -xf "$package.tar.zst"; mv "$package" server

FROM debian:13-slim
RUN useradd --uid 1000 --home-dir /data --shell /usr/sbin/nologin sam-server && mkdir -p /data && chown sam-server:sam-server /data
COPY --from=release --chmod=755 /release/server/sam-server /opt/sam-server/sam-server
COPY --from=release /release/server/web /opt/sam-server/web
COPY --chmod=755 sam-server.sh /usr/local/bin/sam-server
COPY --chmod=755 start.sh /usr/local/bin/start-sam
# The two memory settings: a team of five in 140 MB instead of 370.
ENV MIMALLOC_PURGE_DELAY=0 MIMALLOC_ALLOW_THP=0 \
    SAM_LISTEN=0.0.0.0:8443 SAM_WEB_DIR=/opt/sam-server/web \
    SAM_TLS_CERT_PEM=/data/keys/server-cert.pem SAM_TLS_KEY_PEM=/data/keys/server-key.pem SAM_SECRET_KEY_FILE=/data/keys/secret.key \
    SAM_BACKUP_DIR=/data/backups SAM_BACKUP_AT=02:00 SAM_BACKUP_KEEP=14
VOLUME /data
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8443"]
CMD ["start-sam"]
