#!/bin/sh
# Prints the input-db fingerprint of one directory, with the recipe freeports uses for
# `sha256.<dir>` in metadata.yaml: paths relative to the database root, sorted in byte order,
# each file's sha256 as "<hash>  <path>" lines, and the sha256 of that stream.
#   usage: fingerprint.sh <input-db root> <companies|lists>
cd "$1" || exit 1
find "$2" -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -d' ' -f1
