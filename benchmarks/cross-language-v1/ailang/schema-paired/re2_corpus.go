// Read the pinned RE2 search fixtures and emit the boolean Go search oracle.
// This standalone benchmark tool does not share the pattern compiler.
package main

import (
	"bufio"
	"encoding/json"
	"os"
	"regexp"
	"strconv"
	"strings"
	"unicode/utf8"
)

type observation struct {
	Line         int
	Pattern      string
	Text         string
	Match        bool
	Skip         string
	FixtureMatch bool
}

func main() {
	scanner := bufio.NewScanner(os.Stdin)
	writer := json.NewEncoder(os.Stdout)
	var subjects []string
	var pattern string
	var re *regexp.Regexp
	reading := false
	remaining := 0
	for line := 1; scanner.Scan(); line++ {
		s := scanner.Text()
		if remaining > 0 {
			fields := strings.Split(s, ";")
			if len(fields) != 4 {
				panic("expected four sets of search results")
			}
			text := subjects[len(subjects)-remaining]
			remaining--
			row := observation{Line: line, Pattern: pattern, Text: text, FixtureMatch: fields[1] != "-"}
			switch {
			case re == nil:
				row.Skip = "unsupported-Go-syntax"
			case !utf8.ValidString(text):
				row.Skip = "non-UTF8"
			default:
				row.Match = re.MatchString(text)
				if row.Match != row.FixtureMatch && !strings.Contains(pattern, `\B`) {
					panic("unexpected difference between fixture and Go")
				}
			}
			if err := writer.Encode(row); err != nil {
				panic(err)
			}
			continue
		}
		switch s {
		case "strings":
			reading = true
			subjects = nil
		case "regexps":
			reading = false
		case "Regexp.SearchTests":
			continue
		default:
			if strings.HasPrefix(s, "#") {
				continue
			}
			data, err := strconv.Unquote(s)
			if err != nil {
				panic(err)
			}
			if reading {
				subjects = append(subjects, data)
				continue
			}
			pattern = data
			re, err = regexp.Compile(pattern)
			if err != nil && !strings.Contains(pattern, `\C`) {
				panic(err)
			}
			remaining = len(subjects)
		}
	}
	if scanner.Err() != nil || remaining != 0 {
		panic("incomplete search fixtures")
	}
}
