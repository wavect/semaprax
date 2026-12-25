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
- Every other field of a recursive variant is a Copy scalar or a Copy record.
- A record may hold a recursive variant. A cycle that goes through a record is
  refused (`SPX-T215`, `SPX-T217`).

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

## Refused

| Use | Code | Instead |
| --- | --- | --- |
| A field with `string`, `Bytes`, a vector or a map in a recursive variant | `SPX-T215` | the index of a text in a `Vec<string>` |
| `Vec<Tree>`, also as the field for many children | `SPX-T223` | `variant TreeList { End, Item { first: Tree, rest: TreeList } }` |
| `==` and `!=` | `SPX-T207` | a function that matches both |
| A key or value of a map or set | `SPX-T274` | a scalar |
| `Option<Tree>`, `Result<Tree, …>` | `SPX-T223` | the case without fields, or a variant of your own |
| A type parameter of a recursive variant, or `f<Tree>(…)` | `SPX-T215`, `SPX-T225` | one declaration for each type |
| A record that holds itself | `SPX-T217` | a variant |
| A Core Wasm module without a Web package, or with `--export` | `SPX-W130` | `--target web`, native C11 or `semaprax run` |

A module exports a recursive variant only when its first case names no type
(`SPX-G173`), as `Leaf` above.
