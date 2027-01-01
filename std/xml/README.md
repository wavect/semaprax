# Bounded XML documents

Status: Partial alloc-tier package, source implementation for
[#3925](https://github.com/wavect/semaprax/issues/3925). Its focused tests passed
locally on the interpreter, native C11 and Core Wasm.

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
- Writing XML, XPath, schemas, other encodings and streaming are outside this
  package.

## Local measurement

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
