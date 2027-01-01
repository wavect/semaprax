# Bounded XML documents

Status: Partial alloc-tier package, source implementation for
[#3925](https://github.com/wavect/semaprax/issues/3925). The focused tests of `parse`
passed before chunk scanning was added. The four scan regressions and package
examples passed locally with the interpreter, native C11 and Core Wasm (#4054).

`std.xml` validates one XML 1.0 document held in a `borrow Slice<u8>` and
indexes its nodes for namespace-aware lookup. It is ordinary checked source with
no effects: it opens no path or URL and never resolves an external entity.

Use it from an `owned-data-api.v1` project with `std.xml = "^0.1.0"` in
`[dependencies]`. [examples.spx](src/examples.spx) is a complete caller.

`parse(document, limits)` returns an owned `Tree`. Check `parse_fault(tree)`
first; a refused document has no nodes. The tree holds offsets, not text, so pass
the same document bytes to the later calls.

Nodes are numbered from 0, the root element, in document order. A navigation
function gives -1 when there is no such node.

| Function | Result |
| --- | --- |
| `default_limits()` | `Limits { bytes, depth, nodes, text }` at the ceilings below |
| `node_count(tree)`, `node_kind(tree, node)` | `i64`; kind 1 element, 2 text or CDATA, 0 no such node |
| `node_parent`, `first_child`, `next_sibling` `(tree, node)` | `i64` node of any kind |
| `find_child(document, tree, parent, space, local)` | first child element with this expanded name |
| `find_next(document, tree, node, space, local)` | next sibling element with this expanded name |
| `element_is(document, tree, node, space, local)` | `bool` |
| `element_local`, `element_namespace` `(document, tree, node)` | `Content` |
| `attribute_count(document, tree, node)` | `i64`, without namespace declarations |
| `attribute_named(document, tree, node, space, local)` | attribute index or -1 |
| `attribute_local`, `attribute_namespace`, `read_attribute` `(document, tree, node, index)` | `Content` |
| `attribute_value_is(document, tree, node, index, expected)` | `bool` without allocating |
| `text_size(tree, node)` | decoded bytes, or -1 |
| `text_is(document, tree, node, expected)` | `bool` without allocating |
| `read_text(document, tree, node)` | `Content` |

`Content { data, fault }` holds exactly the decoded bytes, or empty data and
fault 8.

## Scanning supplied chunks

The package tests cover a start tag split across chunks, namespace and
attribute selection, stopping before a malformed end tag, continuing into
that error and completing a document at its exact limits. They passed on the
interpreter, native C11 and Core Wasm ([#4103](https://github.com/wavect/semaprax/issues/4103)).
The [worksheet example](../../examples/worksheet-scan/) supplies chunks from
a ZIP entry and keeps prefix results separate from verified completion.

A scan reads a document in chunks and selects elements by expanded name. It can
stop after the first matches without reading the rest. It applies the same
checks as `parse` to every construct it accepts.

1. `scan_open(limits)` returns the cursor and makes the only allocation.
2. `scan = scan_next(scan, chunk, space, local)` reads on. It can run in a
   `while` loop.
3. Read `scan_status(scan)`, then end with `scan_finish` or `scan_stop`.

| Status | Meaning | Next step |
| --- | --- | --- |
| 0 | The chunk is used up | `scan_next` with the next chunk, or `scan_finish` at the end of the input |
| 1 | A complete element is selected | read it, then `scan_next` with the **same** chunk, or `scan_stop` |
| 2 | `scan_finish` validated the whole document | |
| 3 | `scan_stop` ended the scan; the bytes after `scan_visited` were not judged | |
| 4 | Refused; see `scan_fault` and `scan_offset` | |

| Function | Result |
| --- | --- |
| `scan_default_limits()` | `ScanLimits { bytes: 16777215, depth: 64, retained: 65536 }`, the ceilings |
| `scan_fault(scan)` | fault code below, or 0 |
| `scan_offset(scan)` | document offset of the fault, otherwise the bytes accepted |
| `scan_visited(scan)`, `scan_matches(scan)` | bytes accepted, elements selected |
| `scan_retained(scan)` | most document bytes held at one time |
| `scan_attribute_is(scan, space, local, expected)` | `bool` for the selected element, without allocating |
| `scan_element_size(scan)`, `scan_element_byte(scan, index)` | the selected element as a document, without allocating; -1 when absent |
| `scan_element(scan)` | the same document as `Content`, for `parse` |

The extracted document has the start tags of the ancestors, the source bytes of
the element, and end tags for the ancestors, so `parse` sees the same namespaces.

- The cursor holds the start tags of the open elements, the selected element and
  the construct being read. `retained` bounds their sum, so one text run, comment
  or tag must fit too. The allocation is `retained` plus 1,431 bytes.
- An element inside a selected element is not selected separately.
- A construct is judged when its end has arrived. An unclosed quote or comment
  is therefore fault 2 at the limit, or fault 3 at the end of the input.
- Faults come from left to right. `parse` checks encoding and size first, so
  a document with several faults can give another code there.
- An encoding fault has the offset of the refused byte, a reference that of its
  `&`, an attribute that of its name, and other constructs that of their start.
  A truncated document has its length.
- To find the end of a text run the scan looks at the following `<`. That byte
  is not counted until it is accepted.
- The cursor has the record type `Tree`. `parse_fault` and the lookup functions
  do not apply to it. The scan functions refuse a parsed tree with fault 8,
  as they do a chunk of another length after status 1. The caller must keep
  that chunk unchanged. The cursor checks its length only and never rereads
  the unseen suffix to authenticate it.
- `scan_element` allocates, so it cannot be called in a `while` loop. Compare
  attributes or copy bytes there.

## Names

`space` is the namespace name, not the prefix. Empty bytes mean no namespace, so
`<w:p xmlns:w="u"/>` and `<p xmlns="u"/>` are the same element. An attribute
without a prefix has no namespace, also below a default declaration. Namespace
names compare by decoded bytes.

## Faults

| Code | Meaning |
| --- | --- |
| 1 | Malformed UTF-8, or a character XML 1.0 forbids |
| 2 | A limit is exceeded, or a requested limit is above its ceiling |
| 3 | Not well formed: nesting, a tag, an attribute, a reference, a comment or a declaration |
| 4 | Document type declaration, with or without an external identifier |
| 5 | Entity other than `amp`, `lt`, `gt`, `quot` and `apos` |
| 6 | Undeclared prefix, refused declaration, or two attributes with one expanded name |
| 7 | XML version other than 1.0, or an encoding other than UTF-8 |
| 8 | No such node or attribute, or a document of another length (`Content` only) |

Limits and encoding are checked over the whole document first. After that the
first fault from left to right is reported.

## Limits

| Subject | Ceiling |
| --- | --- |
| Document (`bytes`) | 65,536 bytes |
| Element depth (`depth`), the root counting 1 | 64 |
| Elements and text nodes (`nodes`) | 4,096 |
| Decoded text of all text nodes together (`text`) | 65,536 bytes |
| Attributes and declarations of one element | 64 |
| Attributes of one element sharing a local name under different prefixes | 8 |

The first four can be lowered per call. `parse` allocates 21 bytes per possible
node, estimated from the number of `<`, and at most 86,037.

## Restrictions

- Comments and processing instructions are checked and skipped; they split the
  text around them. CDATA is its own text node. White space inside the root is
  kept as text.
- Line ends are normalized to one line feed, and attribute white space to spaces.
  There is no DTD, so no attribute gets a default value or another type.
- Namespace names are not checked as URIs.
- The caller keeps the document and the tree together. Another document of the
  same length is not detected; it gives wrong answers or a checked failure, never
  a read outside the supplied bytes.
- `parse` and each `Content` function allocate, so they cannot be called in a
  `while` loop (`SPX-T267`); the comparing functions can. One path admits
  2,097,152 bytes, and `parse` is charged 86,037 and a `Content` 65,536.
- Attribute functions scan the start tag again on each call.
- The interpreter's default budget of 1,000,000 steps suits documents of a few
  hundred bytes. Raise `--max-steps` for larger ones.
- Writing XML, XPath, schemas, other encodings and reading from a stream handle
  are outside this package. A scan takes chunks that the caller already has.

## Local measurement

`xml_scan_bounds_visited_and_retained_bytes_on_a_large_document` checks exact
byte counts on a 70,721-byte document with 700 rows. The full scan visited all
70,721 bytes and retained a peak of 118 document bytes. A stop after three
rows visited 320 bytes with the same peak. These counts exclude the fixed
cursor metadata and caller-owned input. The separate timing test was not run.

The ignored `standard_library::xml::office_document_traversal_measurement`
test parses a UTF-8 document with 40 paragraphs, selects text elements by
namespace and local name, and checks their count and decoded byte total.
It does not decompress a ZIP archive.

On an Apple Silicon Mac, one local debug-toolchain observation after the
correctness tests took 584 ms in the interpreter, 317 ms for a native
`-O0` process and 206 ms for a native `-O2` process. Node took 150 ms for
a process running the Core Wasm module four times. These timings exclude
compilation. Process timings include startup and are not directly comparable
to in-process execution.
