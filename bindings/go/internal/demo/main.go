// Command demo is the Go step of examples/cross_language.sh.
package main

import (
	"fmt"
	"log"
	"os"

	"github.com/ishyverma/ariondb/bindings/go"
)

func main() {
	db, err := ariondb.Open(os.Getenv("ARION_DEMO"), os.Getenv("ARION_KEY"), nil)
	if err != nil {
		log.Fatal(err)
	}
	defer db.Close()
	hits, err := db.Recall("ana", ariondb.Query{View: ariondb.As("ana"), Text: "what is Ana allergic to?"})
	if err != nil {
		log.Fatal(err)
	}
	for _, h := range hits {
		fmt.Println("go          recalled:  ", h.Memory.Text)
	}
}
