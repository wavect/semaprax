// Checks cases.json against Go's regexp package, an independent implementation
// of the RE2 dialect. It uses only the Go standard library.
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"reflect"
	"regexp"
)

type findCase struct {
	Pattern, Text string
	Expected      [][]int
}

type replaceCase struct {
	Pattern, Text, Template, Expected string
}

type splitCase struct {
	Pattern, Text string
	Expected      []string
}

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "usage: main CASES")
		os.Exit(2)
	}
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	var cases struct {
		Find    []findCase
		Replace []replaceCase
		Split   []splitCase
	}
	if err := json.Unmarshal(data, &cases); err != nil {
		panic(err)
	}
	failed := false
	check := func(kind, pattern, text string, actual, expected any) {
		if !reflect.DeepEqual(actual, expected) {
			failed = true
			fmt.Printf("%s %q on %q: Go %v, fixture %v\n", kind, pattern, text, actual, expected)
		}
	}
	for _, c := range cases.Find {
		actual := regexp.MustCompile(c.Pattern).FindAllStringSubmatchIndex(c.Text, -1)
		if actual == nil {
			actual = [][]int{}
		}
		check("find", c.Pattern, c.Text, actual, c.Expected)
	}
	for _, c := range cases.Replace {
		actual := regexp.MustCompile(c.Pattern).ReplaceAllString(c.Text, c.Template)
		check("replace", c.Pattern, c.Text, actual, c.Expected)
	}
	for _, c := range cases.Split {
		check("split", c.Pattern, c.Text, regexp.MustCompile(c.Pattern).Split(c.Text, -1), c.Expected)
	}
	if failed {
		os.Exit(1)
	}
	fmt.Printf("%d cases agree with Go regexp\n", len(cases.Find)+len(cases.Replace)+len(cases.Split))
}
