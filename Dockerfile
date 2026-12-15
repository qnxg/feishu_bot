FROM debian:trixie-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

RUN groupadd --system bot \
    && useradd --system --gid bot --no-create-home bot \
    && mkdir -p /app/data /app/logs \
    && chown -R bot:bot /app

WORKDIR /app

COPY --chown=bot:bot \
    target/x86_64-unknown-linux-musl/release/feishu_bot \
    target/x86_64-unknown-linux-musl/release/init_bot \
    /app/

USER bot

STOPSIGNAL SIGINT

ENTRYPOINT ["/app/feishu_bot"]
