#!/bin/sh
# Starts the image on the `real` fixtures, waits for its HEALTHCHECK, checks /health and the root
# page, then stops it as `docker stop` does and requires a clean exit. Usage: check-image.sh IMAGE
set -eu
image=${1:?usage: check-image.sh IMAGE}
engine=${CONTAINER:-docker}
data=$(cd "$(dirname "$0")/../tests/fixtures/real" && pwd)
name=freeports-backend-check-$$
port=${CHECK_PORT:-39300}

cleanup() { "$engine" rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT

# As the owner of the data: the fixtures need not be readable by the image's own user.
"$engine" run -d --name "$name" --user "$(id -u):$(id -g)" -p "127.0.0.1:$port:3000" \
    --read-only --tmpfs /tmp \
    -v "$data/output:/data/output:ro" -v "$data/input-db:/data/input-db:ro" \
    -v "$data/additional:/data/additional:ro" \
    -e FREEPORTS_BACKEND_OUTPUT=/data/output -e FREEPORTS_BACKEND_INPUT_DB=/data/input-db \
    -e FREEPORTS_BACKEND_ADDITIONAL=/data/additional \
    "$image" >/dev/null

status=starting
for _ in $(seq 1 90); do
    status=$("$engine" inspect -f '{{.State.Health.Status}}' "$name")
    [ "$status" = starting ] || break
    sleep 1
done
if [ "$status" != healthy ]; then
    echo "check-image: the container is $status" >&2
    "$engine" logs "$name" >&2
    exit 1
fi

health=$(curl -sf "http://127.0.0.1:$port/health")
case $health in
    *'"status":"ok"'*) ;;
    *) echo "check-image: /health answered $health" >&2; exit 1 ;;
esac
curl -sf -o /dev/null "http://127.0.0.1:$port/"

"$engine" stop -t 30 "$name" >/dev/null
code=$("$engine" inspect -f '{{.State.ExitCode}}' "$name")
if [ "$code" != 0 ]; then
    echo "check-image: the node exited with $code on stop" >&2
    "$engine" logs "$name" >&2
    exit 1
fi
"$engine" logs "$name" 2>&1 | tail -1 | grep -q 'stopped$' || {
    echo "check-image: the node did not log its clean stop" >&2
    "$engine" logs "$name" >&2
    exit 1
}
echo "check-image: $image healthy, answers, stops cleanly"
