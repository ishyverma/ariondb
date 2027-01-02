#!/bin/bash
# try.sh <packages>: installs each package in an empty folder, as a user would, and uses it.
set -e
here=$(cd "$(dirname "$0")" && pwd)
packages=$(cd "$1" && pwd)
work=$(mktemp -d)
cd "$work"

python -m venv py
bin=py/bin; [ -d "$bin" ] || bin=py/Scripts
"$bin/python" -m pip install -q --no-index --only-binary :all: --find-links "$packages/python" ariondb
"$bin/python" "$here/try.py"

mkdir node && cp "$here/try.mjs" node
(cd node && npm init -y >/dev/null && npm install --silent "$packages"/node/*.tgz && node try.mjs)

mkdir cli
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) tar xzf "$packages/cli/arion-linux-x64.tar.gz" -C cli ;;
  Linux-aarch64) tar xzf "$packages/cli/arion-linux-arm64.tar.gz" -C cli ;;
  Darwin-arm64) tar xzf "$packages/cli/arion-macos-arm64.tar.gz" -C cli ;;
  Darwin-x86_64) tar xzf "$packages/cli/arion-macos-x64.tar.gz" -C cli ;;
  *) (cd cli && 7z x "$packages/cli/arion-windows-x64.zip" >/dev/null); windows=1 ;;
esac
export ARION_KEY="a long passphrase"
cli/arion --db cli.arion remember ana "Ana prefers window seats" --about Ana >/dev/null
cli/arion --db cli.arion recall ana "which seat?" | grep -q "window seats"
echo "command line: ok"

# Go needs the GNU toolchain on Windows, which these libraries are not built for.
if [ -z "$windows" ]; then
  mkdir go && cp "$here/try.go.txt" go/main.go
  (cd go && go mod init try 2>/dev/null &&
    go mod edit -require github.com/ishyverma/ariondb/bindings/go@v0.0.0 \
      -replace "github.com/ishyverma/ariondb/bindings/go=$packages/go/module" && go run .)
fi
