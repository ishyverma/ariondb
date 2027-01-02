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
