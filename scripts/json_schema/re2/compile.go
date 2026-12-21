// Command compile turns one pattern into a total automaton for boolean search.
// It receives no documents. Only the SEMAPRAX runtime performs the match.
package main

import (
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"os"
	"regexp/syntax"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

var errLimit = errors.New("limit")

// expansion bounds the work performed by Simplify before it expands repetitions.
func expansion(r *syntax.Regexp) int {
	const cap = 10000
	n := 1
	for _, s := range r.Sub {
		n += expansion(s)
		if n > cap {
			return cap + 1
		}
	}
	if r.Op == syntax.OpRepeat {
		k := r.Max
		if k < 0 {
			k = r.Min + 1
		}
		if k < 1 {
			k = 1
		}
		if n > cap/k {
			return cap + 1
		}
		n *= k
	}
	return n
}

type state struct {
	pcs    []uint32
	prev   rune
	accept bool
	sink   bool
}
type edge struct {
	upper rune
	dest  int
}

func compilePattern(pattern string) ([]byte, error) {
	if len(pattern) > 256 {
		return nil, errLimit
	}
	if !utf8.ValidString(pattern) {
		return nil, fmt.Errorf("invalid UTF-8")
	}
	re, err := syntax.Parse(pattern, syntax.Perl)
	if err != nil {
		return nil, err
	}
	if expansion(re) > 10000 {
		return nil, errLimit
	}
	prog, err := syntax.Compile(re.Simplify())
	if err != nil {
		return nil, err
	}
	if len(prog.Inst) > 10000 {
		return nil, errLimit
	}
	cuts := map[int]bool{0: true, 0x110000: true, 10: true, 11: true, 48: true, 58: true, 65: true, 91: true, 95: true, 96: true, 97: true, 123: true}
	add := func(x rune) {
		if x >= 0 && x <= 0x10ffff {
			cuts[int(x)] = true
			cuts[int(x)+1] = true
		}
	}
	var assertions syntax.EmptyOp
	for _, in := range prog.Inst {
		switch in.Op {
		case syntax.InstEmptyWidth:
			assertions |= syntax.EmptyOp(in.Arg)
		case syntax.InstRune, syntax.InstRune1, syntax.InstRuneAny, syntax.InstRuneAnyNotNL:
			if len(in.Rune) == 1 {
				add(in.Rune[0])
				if syntax.Flags(in.Arg)&syntax.FoldCase != 0 {
					for c := unicode.SimpleFold(in.Rune[0]); c != in.Rune[0]; c = unicode.SimpleFold(c) {
						add(c)
					}
				}
			} else {
				for i := 0; i+1 < len(in.Rune); i += 2 {
					cuts[int(in.Rune[i])] = true
					if in.Rune[i+1] < 0x10ffff {
						cuts[int(in.Rune[i+1])+1] = true
					}
				}
			}
		}
	}
	bounds := make([]int, 0, len(cuts))
	for c := range cuts {
		bounds = append(bounds, c)
	}
	sort.Ints(bounds)
	if len(bounds)-1 > 8192 {
		return nil, errLimit
	}
	// Reuse the visitation vector. Allocating a program-sized vector for
	// every interval made a Unicode class expensive even in dead states.
	work := 0
	seen := make([]int, len(prog.Inst))
	generation := 0
	closure := func(seed []uint32, prev, next rune) ([]uint32, bool, error) {
		generation++
		stack := append([]uint32(nil), seed...)
		out := make([]uint32, 0)
		match := false
		context := syntax.EmptyOpContext(prev, next)
		for len(stack) > 0 {
			work++
			if work > 20000000 {
				return nil, false, errLimit
			}
			pc := stack[len(stack)-1]
			stack = stack[:len(stack)-1]
			if seen[pc] == generation {
				continue
			}
			seen[pc] = generation
			in := &prog.Inst[pc]
			switch in.Op {
			case syntax.InstAlt, syntax.InstAltMatch:
				stack = append(stack, in.Out, in.Arg)
			case syntax.InstCapture, syntax.InstNop:
				stack = append(stack, in.Out)
			case syntax.InstEmptyWidth:
				if syntax.EmptyOp(in.Arg)&context == syntax.EmptyOp(in.Arg) {
					stack = append(stack, in.Out)
				}
			case syntax.InstMatch:
				match = true
			case syntax.InstRune, syntax.InstRune1, syntax.InstRuneAny, syntax.InstRuneAnyNotNL:
				out = append(out, pc)
			}
		}
		return out, match, nil
	}
	classify := func(r rune) rune {
		if r == '\n' && assertions&syntax.EmptyBeginLine != 0 {
			return '\n'
		}
		if assertions&(syntax.EmptyWordBoundary|syntax.EmptyNoWordBoundary) != 0 && syntax.IsWordChar(r) {
			return 'a'
		}
		return '!'
	}
	states := []state{}
	rows := [][]edge{}
	index := map[string]int{}
	intern := func(pcs []uint32, prev rune, sink bool) (int, error) {
		sort.Slice(pcs, func(i, j int) bool { return pcs[i] < pcs[j] })
		pcs2 := pcs[:0]
		for _, p := range pcs {
			if len(pcs2) == 0 || pcs2[len(pcs2)-1] != p {
				pcs2 = append(pcs2, p)
			}
		}
		pcs = pcs2
		var b strings.Builder
		if sink {
			b.WriteByte('S')
		} else {
			b.WriteString(strconv.Itoa(int(prev)))
			for _, p := range pcs {
				b.WriteByte(',')
				b.WriteString(strconv.FormatUint(uint64(p), 10))
			}
		}
		key := b.String()
		if id, ok := index[key]; ok {
			return id, nil
		}
		if len(states) >= 4096 {
			return 0, errLimit
		}
		acc := sink
		// At EOF there is no consuming edge. Include the start instruction
		// here too so an empty match at the very end still counts.
		if !sink {
			_, acc, err = closure(append(append([]uint32(nil), pcs...), uint32(prog.Start)), prev, -1)
			if err != nil {
				return 0, err
			}
		}
		id := len(states)
		index[key] = id
		states = append(states, state{append([]uint32(nil), pcs...), prev, acc, sink})
		return id, nil
	}
	if _, err = intern(nil, -1, false); err != nil {
		return nil, err
	}
	encodedRows := 0
	for i := 0; i < len(states); i++ {
		s := states[i]
		row := []edge{}
		for j := 0; j < len(bounds)-1; j++ {
			lo := rune(bounds[j])
			upper := rune(bounds[j+1] - 1)
			dest := 0
			if s.sink {
				dest = i
			} else {
				// A new search may start at every scalar boundary. All runes
				// in this interval have the same transitions and assertions.
				ready, matched, e := closure(append(append([]uint32(nil), s.pcs...), uint32(prog.Start)), s.prev, lo)
				if e != nil {
					return nil, e
				}
				if matched {
					dest, e = intern(nil, 0, true)
				} else {
					next := make([]uint32, 0, len(ready))
					for _, pc := range ready {
						work++
						if work > 20000000 {
							return nil, errLimit
						}
						in := &prog.Inst[pc]
						if in.MatchRune(lo) {
							next = append(next, in.Out)
						}
					}
					dest, e = intern(next, classify(lo), false)
				}
				if e != nil {
					return nil, e
				}
			}
			if len(row) > 0 && row[len(row)-1].dest == dest {
				row[len(row)-1].upper = upper
			} else {
				row = append(row, edge{upper, dest})
			}
		}
		if len(row) > 8192 {
			return nil, errLimit
		}
		encodedRows += 3 + 5*len(row)
		if 6+2*len(states)+encodedRows > 65535 {
			return nil, errLimit
		}
		rows = append(rows, row)
	}
	size := 6 + 2*len(states)
	for _, row := range rows {
		size += 3 + 5*len(row)
		if size > 65535 {
			return nil, errLimit
		}
	}
	out := make([]byte, size)
	binary.BigEndian.PutUint16(out, uint16(size))
	out[3] = 2
	binary.BigEndian.PutUint16(out[4:], uint16(len(states)))
	pos := 6 + 2*len(states)
	for i, row := range rows {
		binary.BigEndian.PutUint16(out[6+2*i:], uint16(pos))
		binary.BigEndian.PutUint16(out[pos:], uint16(len(row)))
		if states[i].accept {
			out[pos+2] = 1
		}
		pos += 3
		for _, e := range row {
			out[pos] = byte(e.upper >> 16)
			out[pos+1] = byte(e.upper >> 8)
			out[pos+2] = byte(e.upper)
			binary.BigEndian.PutUint16(out[pos+3:], uint16(e.dest))
			pos += 5
		}
	}
	return out, nil
}

func main() {
	data, err := io.ReadAll(io.LimitReader(os.Stdin, 257))
	if err != nil {
		os.Exit(1)
	}
	table, err := compilePattern(string(data))
	if err != nil {
		if errors.Is(err, errLimit) {
			os.Exit(3)
		}
		os.Exit(2)
	}
	if _, err = os.Stdout.Write(table); err != nil {
		os.Exit(1)
	}
}
