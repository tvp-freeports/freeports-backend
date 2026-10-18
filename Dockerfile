# The freeports-backend image: a static (musl) binary on Alpine, run as a non-root user.
# Every setting is given through its FREEPORTS_BACKEND_* variable (docs/configuration.md).
# Works with the classic builder too (no BuildKit-only syntax).

FROM rust:1.94-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
# The dependencies first, in their own layer, so that a change to src/ rebuilds only the crate.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY src src
# cargo decides by modification time: make sure the real sources are newer than the stubs.
RUN touch src/main.rs src/lib.rs && cargo build --release --locked \
    && cp target/release/freeports-backend /freeports-backend

FROM alpine:3.22
RUN adduser -D -H -u 10001 freeports
COPY --from=build /freeports-backend /usr/local/bin/freeports-backend
USER 10001
EXPOSE 3000
# busybox wget; the port follows the setting, the host is the container itself.
HEALTHCHECK --interval=30s --timeout=3s --start-period=30s \
    CMD wget -q -O /dev/null "http://127.0.0.1:${FREEPORTS_BACKEND_PORT:-3000}/health" || exit 1
ENTRYPOINT ["freeports-backend"]
