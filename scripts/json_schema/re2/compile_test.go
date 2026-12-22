package main

import (
	"encoding/binary"
	"fmt"
	"regexp"
	"strings"
	"testing"
)

type testEdge struct {
	upper rune
	dest  int
}
type row struct {
	accept bool
	edges  []testEdge
}

// decode checks the complete wire contract before interpreting the table.
func decode(b []byte) ([]row, error) {
	if len(b) < 6 || int(binary.BigEndian.Uint16(b)) != len(b) || b[2] != 0 || b[3] != 2 {
		return nil, fmt.Errorf("invalid header or size")
	}
	n := int(binary.BigEndian.Uint16(b[4:]))
	if n < 1 || n > 4096 || 6+2*n > len(b) {
		return nil, fmt.Errorf("invalid state count")
	}
	rows := make([]row, n)
	pos := 6 + 2*n
	for i := range rows {
		if int(binary.BigEndian.Uint16(b[6+2*i:])) != pos || pos+3 > len(b) {
			return nil, fmt.Errorf("invalid offset for state %d", i)
		}
		count := int(binary.BigEndian.Uint16(b[pos:]))
		a := b[pos+2]
		pos += 3
		if count < 1 || count > 8192 || a > 1 || pos+5*count > len(b) {
			return nil, fmt.Errorf("invalid row %d", i)
		}
		rows[i].accept = a == 1
		prev := rune(-1)
		for j := 0; j < count; j++ {
			upper := rune(b[pos])<<16 | rune(b[pos+1])<<8 | rune(b[pos+2])
			dest := int(binary.BigEndian.Uint16(b[pos+3:]))
			pos += 5
			if upper <= prev || upper > 0x10ffff || dest >= n {
				return nil, fmt.Errorf("invalid testEdge %d:%d", i, j)
			}
			prev = upper
			rows[i].edges = append(rows[i].edges, testEdge{upper, dest})
		}
		if prev != 0x10ffff {
			return nil, fmt.Errorf("incomplete row %d", i)
		}
	}
	if pos != len(b) {
		return nil, fmt.Errorf("trailing bytes")
	}
	return rows, nil
}
func matches(rows []row, s string) bool {
	state := 0
	for _, r := range s {
		for _, e := range rows[state].edges {
			if r <= e.upper {
				state = e.dest
				break
			}
		}
	}
	return rows[state].accept
}

func TestDifferential(t *testing.T) {
	patterns := []string{"", "a", "^a$", "a|bc", "a*", "a+?", "a{2,4}", "^a{1000}$", ".", "(?s:.)", "[[:alpha:]]+", `\pL+`, `\p{Greek}+`, `[a-z\-]+`, `\Q[a].*\E`, `(?i:ab)c`, `(?m:^a$)`, `\bcat\b`, `\Bcat\B`, `^$`, `^\b$`, `(?:^|$)*`, `(?:a?)*`, `\Afoo\z`, "😀+", "[^a]"}
	patterns = append(patterns, `(?i)^k$`, "(?i:s)", "(?i:k)K", "(?m:^$)", "(?m)(?s)^a.*?b$", "(?P<token>abc)", "(?<x>a)?", "(?U:a.*b)", "(?i)[a-z]+", "[^[:space:]]", `\x{1f600}`, `\P{Greek}`, `[\S\W]`, `\b`, `\B`, "a{0}", "(?:a|ab)+b", "(a|a)*$", "a(b(c|d))+")
	inputs := []string{"", "a", "A", "ab", "abc", "xabcx", "bc", "cat", "a cat!", "scats", "\n", "a\n", "\na\n", "é", "Ω", "字", "😀", "😀😀", "[a].*", "foo", strings.Repeat("a", 1000), strings.Repeat("a", 999), strings.Repeat("a", 1001)}
	inputs = append(inputs, "K", "K", "KK", "ſ", "\r", "\u2028", "\u0000", "\n\n", "abcbd")
	alphabet := []string{"a", "b", "_", "\n", "é", "😀"}
	for _, a := range alphabet {
		for _, b := range alphabet {
			inputs = append(inputs, a+b)
			for _, c := range alphabet {
				inputs = append(inputs, a+b+c)
			}
		}
	}
	patterns = append(patterns, `(?i)\bk\b`)
	inputs = append(inputs, "a K!", "aKz", "sky", "k_")
	comparisons := 0
	for _, p := range patterns {
		t.Run(p, func(t *testing.T) {
			want, err := regexp.Compile(p)
			if err != nil {
				t.Fatal(err)
			}
			data, err := compilePattern(p)
			if err != nil {
				t.Fatalf("compile: %v", err)
			}
			again, err := compilePattern(p)
			if err != nil || string(again) != string(data) {
				t.Fatal("non-deterministic encoding")
			}
			rows, err := decode(data)
			if err != nil {
				t.Fatal(err)
			}
			for _, s := range inputs {
				comparisons++
				if got, w := matches(rows, s), want.MatchString(s); got != w {
					t.Errorf("pattern %q input %q: got %v want %v", p, s, got, w)
				}
			}
		})
	}
	t.Logf("%d differential comparisons", comparisons)
}
func TestRejectedPatterns(t *testing.T) {
	for _, p := range []string{"(", "[", "a{2,1}", `\k`, "(?=a)", strings.Repeat("a", 257), "(a|b)*a(a|b){12}"} {
		t.Run(p, func(t *testing.T) {
			if _, err := compilePattern(p); err == nil {
				t.Errorf("expected rejection for %q", p)
			}
		})
	}
}
