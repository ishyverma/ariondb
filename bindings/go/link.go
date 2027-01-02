package ariondb

// Links the library built in this repository. A release replaces this file: see scripts/release/pack-go.sh.

/*
#cgo CFLAGS: -I${SRCDIR}/../../crates/ariondb-ffi/include
#cgo LDFLAGS: ${SRCDIR}/../../target/release/libariondb_ffi.a
#cgo linux LDFLAGS: -lm -ldl -lpthread
*/
import "C"
