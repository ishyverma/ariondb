#!/bin/sh
# Every package must carry the same version, and a release tag must match it.
cd "$(dirname "$0")/../.." || exit 1
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
grep -q "^version = \"$v\"" bindings/python/pyproject.toml || { echo "pyproject.toml is not at $v"; exit 1; }
grep -q "\"version\": \"$v\"" bindings/node/package.json || { echo "package.json is not at $v"; exit 1; }
grep -q "^ariondb = .*version = \"$v\"" Cargo.toml || { echo "the ariondb dependency is not at $v"; exit 1; }
case "$1" in refs/tags/*) [ "$1" = "refs/tags/v$v" ] || { echo "$1 is not v$v"; exit 1; } ;; esac
echo "version $v"
