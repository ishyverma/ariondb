#!/bin/sh
# pack-go.sh <folder with libariondb_*.a>: makes <folder>/module, a Go module that needs no Rust.
# The libraries sit beside the Go files so that `go mod vendor` keeps them.
set -e
libs=$(cd "$1" && pwd)
cd "$(dirname "$0")/../.."
mkdir -p "$libs/module"
cp bindings/go/ariondb.go bindings/go/go.mod LICENSE crates/ariondb-ffi/include/ariondb.h "$libs/module/"
mv "$libs"/libariondb_*.a "$libs/module/"
cat > "$libs/module/link.go" <<'GO'
//go:build (darwin || linux) && (amd64 || arm64)

package ariondb

/*
#cgo CFLAGS: -I${SRCDIR}
#cgo darwin,arm64 LDFLAGS: ${SRCDIR}/libariondb_darwin_arm64.a
#cgo darwin,amd64 LDFLAGS: ${SRCDIR}/libariondb_darwin_amd64.a
#cgo linux,arm64 LDFLAGS: ${SRCDIR}/libariondb_linux_arm64.a -lm -ldl -lpthread
#cgo linux,amd64 LDFLAGS: ${SRCDIR}/libariondb_linux_amd64.a -lm -ldl -lpthread
*/
import "C"
GO
