#!/bin/sh
# Runs what TrueNAS would run: the app rendered by TrueNAS' renderer (scripts/truenas.sh) from
# basic-values.yaml, its datasets replaced by the `real` fixtures and its user by the owner of
# the data, started with `docker compose`; it must turn healthy and stop cleanly.
# Needs the image: make image.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
data=$root/tests/fixtures/real
work=$root/target/truenas-run
port=${CHECK_PORT:-39303}
project=freeports-backend-truenas-check
mkdir -p "$work"

# TrueNAS refuses to mount paths outside its pools, so the answers name datasets under /mnt and
# the rendered file is pointed at the fixtures afterwards.
sed -e "s|/opt/tests/freeports|/mnt/check|" -e "s|user: 568|user: $(id -u)|" \
    -e "s|group: 568|group: $(id -g)|" -e "s|port_number: 8080|port_number: $port|" \
    "$root/deploy/truenas/freeports-backend/templates/test_values/basic-values.yaml" > "$work/values.yaml"
"$root/scripts/truenas.sh" "$work/values.yaml" >/dev/null
sed "s|/mnt/check|$data|" "$root/dist/freeports-backend-truenas.yaml" > "$work/compose.yaml"
rm "$root/dist/freeports-backend-truenas.yaml"

compose() { docker compose -p "$project" -f "$work/compose.yaml" "$@"; }
trap 'compose down >/dev/null 2>&1 || true' EXIT
compose up -d --quiet-pull 2>/dev/null
container=$(compose ps -q)

status=starting
for _ in $(seq 1 90); do
    status=$(docker inspect -f '{{.State.Health.Status}}' "$container")
    [ "$status" = starting ] || break
    sleep 1
done
if [ "$status" != healthy ]; then
    echo "check-truenas-run: the app is $status" >&2
    compose logs >&2
    exit 1
fi
compose stop >/dev/null 2>&1
code=$(docker inspect -f '{{.State.ExitCode}}' "$container")
if [ "$code" != 0 ]; then
    echo "check-truenas-run: the node exited with $code on stop" >&2
    compose logs >&2
    exit 1
fi
echo "check-truenas-run: the app TrueNAS renders turns healthy and stops cleanly"
