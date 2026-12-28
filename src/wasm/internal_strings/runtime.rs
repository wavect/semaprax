//! Private standalone host. The toolkit shares byte search and sorted storage with the browser.

use crate::diagnostic::quote_json;

#[cfg(test)]
mod tests;

pub(super) fn render(
    descriptor: &str,
    wasm_sha256: &str,
    wasm_byte_length: usize,
    integer_conversions: bool,
) -> String {
    let runtime = crate::bounded_output::budgeted_format(format_args!(
        "// semaprax.wasm-internal-strings.runtime.v1\nconst DESCRIPTOR={descriptor};\nconst EXPECTED_SHA256={};\nconst EXPECTED_BYTES={wasm_byte_length};\n{}\n{}\n{}",
        quote_json(wasm_sha256),
        include_str!("runtime/input.js"),
        include_str!("runtime/arena.js"),
        include_str!("runtime/facade.js"),
    ));
    if !integer_conversions {
        return runtime;
    }
    const STATUS_GUARD: &str = "status<0||status>11||memory.buffer";
    const CAPACITY_CASE: &str =
        "else if(status===11)result=Object.freeze({kind:\"capacity\",cause});";
    assert_eq!(runtime.matches(STATUS_GUARD).count(), 1);
    assert_eq!(runtime.matches(CAPACITY_CASE).count(), 1);
    runtime
        .replacen(
            STATUS_GUARD,
            "status<0||(status>11&&status!==21)||memory.buffer",
            1,
        )
        .replacen(
            CAPACITY_CASE,
            "else if(status===11)result=Object.freeze({kind:\"capacity\",cause});\n      else if(status===21)result=Object.freeze({kind:\"failure\",domain:\"semaprax.convert.v1\",code:1});",
            1,
        )
}

// The arena and toolkit templates also ship in frozen standalone profiles.
// Only text-toolkit-v1 substitutes the browser's pure byte matcher. Leave
// authentication, range checks and output publication in their original order.
fn share_byte_search(arena: &mut String, operations: &mut String) {
    const START: &str = "  const findBytes = (value, needle, from) => {";
    const END: &str = "  // Checked toolkit imports return selected status;";
    let browser = crate::wasm::browser_runtime();
    assert_eq!(browser.matches(START).count(), 1);
    assert_eq!(browser.matches(END).count(), 1);
    let matcher = &browser[browser.find(START).unwrap()..browser.find(END).unwrap()];

    const CONTAINS: &str = "      for(let i=0;i<=a.length-b.length;i++)if(prefix(a,b,i))return 1;
      return 0;";
    const FIND: &str = "      let found=-1n;
      outer:for(let i=Number(from);i<=value.length-needle.length;i++){
        for(let j=0;j<needle.length;j++)if(value[i+j]!==needle[j])continue outer;
        found=BigInt(i);break;
      }";
    assert_eq!(arena.matches(CONTAINS).count(), 1);
    assert_eq!(operations.matches(FIND).count(), 1);
    *arena = arena.replacen(CONTAINS, "      return findBytes(a,b,0)>=0?1:0;", 1);
    *operations = operations.replacen(
        FIND,
        "      const found=BigInt(findBytes(value,needle,Number(from)));",
        1,
    );
    operations.insert_str(0, matcher);
}

// Keep the browser template directly usable by independent host tests.
// Share only the rank, comparison and movement logic. The toolkit keeps
// its own token authentication, byte limits, output slots and settlement.
fn toolkit_collections() -> String {
    const START: &str = "  // BEGIN shared sorted collection storage\n";
    const END: &str = "  // END shared sorted collection storage\n";
    const SLOT: &str = "  // INSERT shared sorted collection storage\n";
    let browser = crate::wasm::browser_runtime();
    let toolkit = include_str!("runtime/collections.js");
    assert_eq!(browser.matches(START).count(), 1);
    assert_eq!(browser.matches(END).count(), 1);
    assert_eq!(toolkit.matches(SLOT).count(), 1);
    let (_, tail) = browser.split_once(START).expect("collection storage start");
    let (storage, _) = tail.split_once(END).expect("collection storage end");
    toolkit.replacen(SLOT, storage, 1)
}

/// Connect the staging of `runtime/output.js`: a call starts empty, a settled
/// success carries both channels, and every other outcome drops them.
fn add_text_output(arena: &mut String, facade: &mut String) {
    fn insert(text: &mut String, at: &str, new: &str) {
        assert_eq!(text.matches(at).count(), 1, "{at}");
        *text = text.replacen(at, new, 1);
    }
    insert(
        arena,
        "  const imports=Object.create(null);",
        "  const textOutput=createTextOutput({authenticate,checkedMemory,fail});\n  Object.assign(operations,textOutput.operations);\n  const imports=Object.create(null);",
    );
    insert(
        arena,
        "active=true;toolkit.begin()",
        "active=true;toolkit.begin();textOutput.begin()",
    );
    insert(
        arena,
        "    imports:Object.freeze(imports),",
        "    imports:Object.freeze(imports),takeOutput:textOutput.take,",
    );
    insert(
        facade,
        "status>=0&&status<=11||",
        "status>=0&&status<=11||status===72||",
    );
    insert(
        facade,
        "const cause=arena.settle(status);",
        "const cause=arena.settle(status),output=arena.takeOutput(status);",
    );
    insert(
        facade,
        "Object.freeze({kind:\"success\",value})",
        "Object.freeze({kind:\"success\",value,stdout:output.stdout,stderr:output.stderr})",
    );
    insert(
        facade,
        "else result=Object.freeze({kind:\"failure\",domain:",
        "else if(status===72)result=Object.freeze({kind:\"failure\",domain:\"semaprax.command-output.v1\",code:1});\n      else result=Object.freeze({kind:\"failure\",domain:",
    );
}

/// Render the additive profile without changing any byte of the frozen host.
pub(super) fn render_toolkit(
    descriptor: &str,
    wasm_sha256: &str,
    wasm_byte_length: usize,
    program: &crate::hir::ResolvedProgram,
    closure: &super::Closure,
    literal_format: bool,
    toolkit: bool,
) -> String {
    // Admission already authenticated this executable closure. Borrow its
    // functions: unrelated HIR, proofs, instances and declarations neither
    // need a second allocation nor contribute host imports.
    let selected = closure.functions(program);
    let (operations, uses_byte_get) =
        crate::wasm::aggregate::text_toolkit::selected_functions(selected.clone());
    let writes_output = crate::wasm::aggregate::text_output::selected(selected.clone());
    let collections = crate::wasm::aggregate::map_collections::selected_functions_use(selected);
    let names = ["from_i64", "from_usize", "compare"]
        .into_iter()
        .chain(
            operations
                .into_iter()
                .map(crate::wasm::aggregate::text_toolkit::import_name),
        )
        .chain(writes_output.then_some(crate::wasm::aggregate::text_output::IMPORT_NAME))
        .chain(
            collections
                .then_some(["spx_collection_checked_v2", "spx_collection_drop_v2"])
                .into_iter()
                .flatten(),
        )
        .chain(uses_byte_get.then_some("spx_bytes_get"))
        .map(quote_json)
        .collect::<Vec<_>>()
        .join(",");
    let mut input = include_str!("runtime/input.js").replace(
        "\"contains\",\"drop\"]);",
        &format!("\"contains\",\"drop\",{names}]);"),
    );
    input = input
        .replace(
            "const IMPORT_NAMES=Object.freeze(",
            "const ENV_IMPORT_NAMES=Object.freeze([\"spx_bytes_get\",\"spx_collection_checked_v2\",\"spx_collection_drop_v2\"]);\nconst IMPORT_NAMES=Object.freeze(",
        )
        .replace(
            "item.module!==\"semaprax.internal-strings.v1\"",
            "item.module!==(ENV_IMPORT_NAMES.includes(item.name)?\"env\":\"semaprax.internal-strings.v1\")",
        );
    let mut arena = include_str!("runtime/arena.js")
        .replace("function createArena(fail,isPoisoned){", "function createArena(fail,isPoisoned,options){")
        .replace("  const imports=Object.create(null);", "  const toolkit=createToolkitOperations({authenticate,mint,checkedMemory,fail,options});\n  Object.assign(operations,toolkit.operations);\n  const imports=Object.create(null);")
        .replace("cumulative=0;cause=null;active=true", "cumulative=0;cause=null;active=true;toolkit.begin()");
    let mut facade = include_str!("runtime/facade.js")
        .replace("instantiate(input)", "instantiate(input,options={})")
        .replace("createArena(fail,()=>poisoned)", "createArena(fail,()=>poisoned,options)")
        .replace("status<0||status>11", "!(status>=0&&status<=11||status>=21&&status<=25||status>=65&&status<=71)")
        .replace("domain:status<=8?\"semaprax.arithmetic.v1\":\"semaprax.contract.v1\",code:status<=8?status:status-8", "domain:status<=8?\"semaprax.arithmetic.v1\":status<=10?\"semaprax.contract.v1\":status<=22?\"semaprax.convert.v1\":status<=25?\"semaprax.text.v1\":\"semaprax.filesystem.v1\",code:status<=8?status:status<=10?status-8:status<=22?status-20:status<=25?status-22:status-64");
    if collections {
        arena = arena.replace("  const imports=Object.create(null);", "  function refuseCapacity(reason){requireActive();if(cause!==null)fail();cause=reason;return 11}\n  const collections=createCollectionOperations({authenticate,mint,checkedMemory,requireActive,refuseCapacity,fail,options});\n  Object.assign(operations,collections.operations);\n  const imports=Object.create(null);")
            .replace("active=true;toolkit.begin()", "active=true;toolkit.begin();collections.begin()")
            .replace("active=false;return cause", "collections.settle();active=false;return cause");
        facade = facade.replace("arena.imports}", "arena.imports,env:arena.imports}")
            .replace("status>=21&&status<=25", "status>=21&&status<=33")
            .replace("status<=25?\"semaprax.text.v1\":\"semaprax.filesystem.v1\"", "status<=25?\"semaprax.text.v1\":status<=29?\"semaprax.map.v1\":status<=33?\"semaprax.map.v2\":\"semaprax.filesystem.v1\"")
            .replace("status<=25?status-22:status-64", "status<=25?status-22:status<=29?status-25:status<=33?status-29:status-64");
    }
    if literal_format {
        const CAUSE: &str = "(status===11)!==(cause!==null)";
        const RANGE: &str = "status>=0&&status<=11||";
        const FAILURE: &str = "else result=Object.freeze({kind:\"failure\",domain:";
        assert_eq!(arena.matches(CAUSE).count(), 1);
        assert_eq!(facade.matches(RANGE).count(), 1);
        assert_eq!(facade.matches(FAILURE).count(), 1);
        arena = arena.replacen(CAUSE, "(status===11||status===34)!==(cause!==null)", 1);
        facade = facade.replacen(RANGE, "status>=0&&status<=11||status===34||", 1)
            .replacen(FAILURE,
                "else if(status===34)result=Object.freeze({kind:\"failure\",domain:\"semaprax.string-format.v1\",code:1});\n      else result=Object.freeze({kind:\"failure\",domain:", 1);
    }
    facade = facade.replace(
        "Object.freeze({\"semaprax.internal-strings.v1\":arena.imports})",
        "Object.freeze({\"semaprax.internal-strings.v1\":arena.imports,env:arena.imports})",
    );
    if writes_output {
        add_text_output(&mut arena, &mut facade);
    }
    let mut operations = if collections {
        format!(
            "{}\n{}",
            include_str!("runtime/toolkit.js"),
            toolkit_collections()
        )
    } else {
        include_str!("runtime/toolkit.js").to_owned()
    };
    if toolkit {
        share_byte_search(&mut arena, &mut operations);
    }
    if writes_output {
        operations.push('\n');
        operations.push_str(include_str!("runtime/output.js"));
    }
    crate::bounded_output::budgeted_format(format_args!(
        "// semaprax.wasm-text-toolkit.runtime.v1\nconst DESCRIPTOR={descriptor};\nconst EXPECTED_SHA256={};\nconst EXPECTED_BYTES={wasm_byte_length};\n{input}\n{operations}\n{arena}\n{facade}",
        quote_json(wasm_sha256)
    ))
}
