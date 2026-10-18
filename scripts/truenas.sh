#!/bin/sh
# The TrueNAS app (deploy/truenas/freeports-backend), checked or rendered with TrueNAS' own
# validator and renderer, installed into target/truenas-venv from a pinned commit of
# github.com/truenas/apps_validation. Needs python3 (with venv) and git.
#
#   truenas.sh               check the app (scripts/truenas.py check)
#   truenas.sh VALUES.yaml   render your answers into dist/freeports-backend-truenas.yaml
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
ref=${TRUENAS_APPS_VALIDATION_REF:-e9d80c8572fa9978581516dc3fedf808ce11a148}
venv=$root/target/truenas-venv
app=$root/deploy/truenas/freeports-backend

if [ "$(cat "$venv/.ref" 2>/dev/null || true)" != "$ref" ]; then
    rm -rf "$venv"
    python3 -m venv "$venv"
    # docker and bcrypt: imported by TrueNAS' template library itself.
    "$venv/bin/pip" install -q "git+https://github.com/truenas/apps_validation.git@$ref" docker bcrypt
    echo "$ref" > "$venv/.ref"
fi

if [ $# -eq 0 ]; then
    "$venv/bin/python" "$root/scripts/truenas.py" check "$app"
else
    mkdir -p "$root/dist"
    "$venv/bin/python" "$root/scripts/truenas.py" render "$app" "$1" "$root/dist/freeports-backend-truenas.yaml"
fi
