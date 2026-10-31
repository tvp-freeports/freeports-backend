#!/bin/bash
# Adds the validation documents to `tiny/output/run.json`, with the commands a producer and a
# replicator use, and collects the grants of the record into `tiny/additional/grants/output.json`.
#
# Run it after `python3 make_run_record.py`, with `freeports-validate` and `jq` on the PATH. The
# keys are made for the occasion in a throwaway keyring, so the fingerprints change at each run.
# The replicator grants as after an identical replay, though no run is repeated: the fixture is
# about what the node serves, not about the replay. The record carries the methodologies both grant
# under; ENGINE is the engine repository (default: the sibling of this repository), where the
# general methodology is.
#
#     ./sign_run_record.sh

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ENGINE="${ENGINE:-$HERE/../../../analysis_finance_reports}"
OUTPUT="$HERE/tiny/output"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

export GNUPGHOME="$WORK/gnupg" XDG_CACHE_HOME="$WORK/cache" XDG_CONFIG_HOME="$WORK/config" NO_COLOR=1
unset FREEPORTS_CONFIG_FILE
mkdir -m 700 "$GNUPGHOME"
fingerprint() { gpg --list-keys --with-colons "$1" | awk -F: '/^fpr:/{print $10; exit}'; }
for who in "Fixture Producer <producer@example.org>" "Fixture Replicator <replicator@example.org>"; do
    gpg --batch --passphrase '' --quick-gen-key "$who" ed25519 sign never 2>/dev/null
done

SOURCE="file://$ENGINE/docs/source/validation/*.rst"
as() {  # as <email> <command...>: the command, in the name of the key of that email
    local key
    key=$(fingerprint "$1"); shift
    freeports-validate --repo run.json --key-id "$key" --source "$SOURCE" --offline "$@"
}

cd "$OUTPUT"
jq '.validation.documents = {}' run.json > "$WORK/run.json" && mv "$WORK/run.json" run.json

as producer@example.org create-document
as producer@example.org sign-document
as producer@example.org grant run.json with "run production"

as replicator@example.org create-document
as replicator@example.org sign-document
as replicator@example.org grant run.json with "run replication"

# The deployer's paths are not kept in the fixture.
as producer@example.org collect \
    | jq --arg root "$ENGINE" '.repository.root = "/home/deployer/output"
        | .sources = ["file:///home/deployer/validation/*.rst"]
        | walk(if type == "string" then sub($root; "/home/deployer") else . end)' \
    > "$HERE/tiny/additional/grants/output.json"
echo "signed $OUTPUT/run.json; collected tiny/additional/grants/output.json"
