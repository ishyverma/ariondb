#!/bin/sh
# tag-go.sh <module folder> <v0.1.0>: pushes the Go module as the tag bindings/go/v0.1.0.
# The built libraries live only in that tag, so main stays small.
set -e
module=$(cd "$1" && pwd)
tag="bindings/go/$2"
cd "$(dirname "$0")/../.."
tree=$(mktemp -d)/go
git worktree add -q --detach "$tree"
git -C "$tree" rm -rq bindings/go
mkdir -p "$tree/bindings/go"
cp "$module"/* "$tree/bindings/go/"
git -C "$tree" add -f bindings/go
git -C "$tree" -c user.name=github-actions -c user.email=github-actions@users.noreply.github.com commit -qm "Go module $2, with built libraries"
git -C "$tree" push -q origin "HEAD:refs/tags/$tag"
git worktree remove --force "$tree"
