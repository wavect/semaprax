# Recursive Variants v1

Status: implemented for the interpreter, native C11 and Web packages.

Audience: language users, agent authors, and compiler contributors.

A case field may name its own variant, or a variant that leads back to it. The
field then refers to an immutable node:

```semaprax
module app.tree;

variant Tree {
    Leaf,
    Node { left: Tree, key: i64, right: Tree },
}

fn insert(tree: Tree, key: i64) -> Tree {
    match tree {
        Tree::Leaf => Tree::Node { left: Tree::Leaf, key: key, right: Tree::Leaf },
        Tree::Node { left, key: here, right } => if key < here {
            Tree::Node { left: insert(left, key), key: here, right: right }
        } else {
            if key > here { Tree::Node { left: left, key: here, right: insert(right, key) } } else { tree }
        },
    }
}

fn total(tree: Tree) -> i64 {
    match tree {
        Tree::Leaf => 0,
        Tree::Node { left, key, right } => total(left) + key + total(right),
    }
}

fn main() -> i64 {
    let mut root = Tree::Leaf;
    for key in [5, 2, 8] {
        root = insert(root, key);
    }
    total(root)
}
```

## The rule

- A *recursive variant* has no type parameters and lies on a cycle of case
  fields. `Json` with a case of `Items`, and `Items` with a field of `Json`, are
  both recursive.
- A *node field* is a case field whose type is a recursive variant, also in a
  variant that is not recursive itself.
- A *text field* is a `string` field of a recursive variant ([below](#texts)).
- Every other field of a recursive variant is a Copy scalar or a Copy record.
- A record may hold a recursive variant. A cycle that goes through a record is
  refused (`SPX-T215`, `SPX-T217`).

A `Vec` stores a recursive variant whose payloads are Copy scalars and nodes
of the variant itself, at most 7 values over all cases (#3055,
[Owned Bounded Vec v2](OWNED-BOUNDED-VEC-V2.md#a-vector-of-a-variant)): a row
holds the address of each node, and a node lives longer than any vector.

A value of a recursive variant is Copy. It is a parameter, a result, a local, a
`let mut` that a loop assigns, a scrutinee of `match` and a field of a Copy
record, as any other Copy variant. A loop body builds nodes and reads them from
such a record, `index = Index { root: insert(index.root, key) }`. No program changes a node, so two values may
share one, and a cycle of nodes cannot be made.

## Nodes

Constructing a case copies the value of each node field into a new node. Binding
the field in a `match` reads it and makes none. So `Tree::Leaf` in a node field
is a node as well.

- One call by the host, such as one run of `main`, makes at most **1,048,576
  nodes**. The next one ends the run with `semaprax.runtime.v1` code 4, on every
  engine. A host without memory for a node ends it with the same status.
- Nodes live until that call returns. Assigning `root` frees nothing, so a
  program that inserts `n` keys into a tree of depth `d` makes about `2 * n * d`
  nodes.
- The nodes are released block by block, without recursion: a chain of a million
  nodes needs no stack.

## Texts

A case field of a recursive variant may be a `string`: a name in an expression
tree, a key in a table, a text in a JSON value.

```semaprax
module app.table;

variant Table {
    End,
    Entry { key: string, value: i64, rest: Table },
}

fn find(table: Table, wanted: borrow str) -> i64 {
    match table {
        Table::End => 0,
        Table::Entry { key, value, rest } => if key == wanted { value } else { find(rest, wanted) },
    }
}

fn main() -> i64 {
    let table = Table::Entry { key: "fig", value: 3, rest: Table::End };
    find(Table::Entry { key: "plum", value: 4, rest: table }, "fig")
}
```

- **Owner.** The node store owns the bytes. `Expr::Name { text: name }` reads
  `name` and copies its bytes into the store. `name` stays with its owner and is
  released as after any other call that reads it. No text of a node can change.
- **`match`.** An arm gets a borrowed `str`: `Expr::Name { text } => …`. The view
  is valid until the call of the host returns. Where a `string` is needed, the
  compiler writes the visible copy `string_from_str(text)`, as for a parameter.
- **Sharing.** A field that is given such a name, `Table::Entry { key: key, value:
  2, rest: rest }`, copies no byte: both nodes refer to one text. A `str` that is
  not such a name, as a parameter, is copied through a `string`.
- **Cost of a copy.** A value holds the address and the length of a text: 16
  bytes in native C11, 8 in a Web module. Copying a value or making a node from
  it copies these and no text. The variant stays Copy.
- **Release.** With the nodes, block by block, when the call returns. A text needs
  no cleanup of its own, and no release follows a chain.
- **Limits.** The texts of one call by the host hold at most **67,108,864 bytes**
  together, and each copied text counts as one of the 1,048,576 nodes. The next one
  over either limit ends the run with
  `semaprax.runtime.v1` code 4, on every engine.

Where the variant is imported from another module, an arm's name is a `str` as
well, but the copies and a comparison with a `string` are written out:
`string_from_str(key)`, `key == string_as_str(name)`. A variant that is not
recursive itself owns its `string` fields, as before, and has no node field
beside them.

The parser reads the field type as `str`, and `fmt` prints it as `string`. The resolver wraps the initializer in
one call of `core.list.text(text: borrow string) -> str`, which no source can
name, or leaves the name of an arm as it is. HIR validation refuses, and forged
tests show, a text field with any other initializer (a parameter, a local, a
literal, a node call), such a call in another field or with an argument that is
no `string`, a `str` field in a variant that is not recursive, in a record or in
a class, and an arm that takes a text by value or by move.

A function that walks the data by calling itself keeps the
[limit of 256 frames](SELF-TAIL-CALLS-V1.md). A `let mut` and a `while` with
`match` follow a chain of any length. A Web module keeps the values of all
frames in 64 KiB. A function that constructs in several arms can use more than
256 bytes a call; its recursion then ends before the frame limit, with a trap.

## Lowering

The resolver wraps the initializer of a node field in one call of
`core.list.node<T>(value: T) -> T`, which no source can name. Its meaning is the
identity; its failure is the status above. The call has the identity of the
initializer, and the initializer that of argument zero below it. HIR validation
refuses a node field without the call, and another case field with it. Canonical
source and the tools that map to it show only the initializer.

Type facts take a node field as a Copy scalar, which also ends their walk over
the types. A layout has the address of the node: 8 bytes in native C11, 4 in a
Web module.

| Engine | Node |
| --- | --- |
| Interpreter | a shared value that the evaluator keeps |
| Native C11 | a `struct` in blocks of the context, from 64 KiB |
| Web package | the same in 64 KiB blocks of the module memory |

| Engine | Text |
| --- | --- |
| Interpreter | a shared byte slice, which the nodes keep |
| Native C11 | its bytes in the same blocks |
| Web package | a module text, listed beside the nodes; it takes nothing from the entries and bytes that the program may own |

## Refused

| Use | Code | Instead |
| --- | --- | --- |
| A field with `Bytes`, a vector, a map or a record that owns data in a recursive variant | `SPX-T215`, `SPX-T268` | the fields of the record in the case; the index of a row in a vector |
| `Vec<Tree>` as the field for many children, and a `Vec` of a recursive variant with a text or with a node of another variant | `SPX-T223`, `SPX-T281` | `variant TreeList { End, Item { first: Tree, rest: TreeList } }` |
| `==` and `!=` | `SPX-T207` | a function that matches both |
| A key or value of a map or set | `SPX-T274` | a scalar |
| `Option<Tree>`, `Result<Tree, …>` | `SPX-T223` | the case without fields, or a variant of your own |
| A type parameter of a recursive variant, or `f<Tree>(…)` | `SPX-T215`, `SPX-T225` | one declaration for each type |
| A record that holds itself | `SPX-T217` | a variant |
| A Core Wasm module without a Web package, or with `--export` | `SPX-W130` | `--target web`, native C11 or `semaprax run` |

A module exports a recursive variant only when its first case names no type and
holds no text (`SPX-G173`), as `Leaf` above.
