"""Rebuild the two private images against a pinned source checkout and an external Cargo cache."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
REVISION = "81bb4733bbc3caefcb5be6873d7ef11e5085b6b5"
IMAGES = {"cap64": "semaprax_app903_scope", "retained128": "semaprax_retained903_scope"}


def driver(root):
    owner = root / "tests/project/standard_library/application_json"
    canonical = owner.with_suffix(".rs").read_text().split("fn canonical(source:", 1)[1].split("\n}", 1)[0]
    helpers = "use semaprax::{format,parse,project}; use std::path::Path;fn canonical(source:" + canonical + "\n}"
    modules = []
    for case, filename in [("catalog", "catalog_scoped_records.rs"), ("shift", "shiftsim_typed_records.rs")]:
        path = owner / "owned" / filename
        source = path.read_text()
        if case == "catalog":
            body = source[source.index("const EXAMPLE:"):source.index("fn hex(")]
            body += source[source.index("fn stage(root:"):source.index("    .unwrap();\n    for entry")]
            body = body.replace("fn stage(root: &Path) {", "pub fn run(root: &Path) -> Result<(),Vec<semaprax::diagnostic::Diagnostic>> {")
        else:
            body = source[source.index("const EXAMPLE:"):source.index("fn assert_one_diagnostic_line")]
            body += "pub fn run(root:&Path)->Result<(),Vec<semaprax::diagnostic::Diagnostic>>{\n"
            start = source.index("fn typed_record_shiftsim_")
            body += source[source.index("    write_example(&root);", start):source.index("    .unwrap();\n    for entry", start)]
        for anchor, label in [("let revision = snapshot.retain_revision();", "REACHED PROJECT CALLBACK"),
                              ("let bundle = project::derive_json_codec_plan", "ENTER DERIVATION"),
                              ("project::verify_json_codec_plan", "ENTER VERIFICATION")]:
            assert body.count(anchor) == 1
            body = body.replace(anchor, f'eprintln!("{label}");' + anchor)
        body += "?;drop(bundle);Ok(())\n}"
        body = re.sub(r'(include_(?:str|bytes)!\(")([^"]+)("\))',
                      lambda m: m[1] + str((path.parent / m[2]).resolve()) + m[3], body)
        modules.append("mod app903_" + case + "{" + helpers + body + "}")
    return "\n".join(modules) + '\nfn main(){let a=std::env::args().skip(1).collect::<Vec<_>>();let p=std::path::Path::new(&a[1]);let out=match a[0].as_str(){"catalog"=>app903_catalog::run(p),"shift"=>app903_shift::run(p),_=>panic!()};println!("OUTCOME {out:?}");}\n'


def mapped(text, replacements):
    for before, after in replacements.items():
        text = text.replace(before, str(after))
    return text


def stage_image(root, target, image, harness):
    # Materialize the patch paths. Adjacent Rust modules and static assets remain
    # read-only links to the pinned checkout, including relative include! paths.
    patch = (HERE / (image + ".patch")).read_text()
    touched = {Path(p) for p in re.findall(r"^\+\+\+ b/(.+)$", patch, flags=re.M)}
    touched.add(Path("src/lib.rs"))

    def stage_dir(relative):
        dest = target / relative
        dest.mkdir()
        for source in (root / relative).iterdir():
            if source.name in {".git", "target"}:
                continue
            path = relative / source.name
            if path in touched:
                (target / path).write_bytes(source.read_bytes())
            elif any(path in item.parents for item in touched):
                stage_dir(path)
            else:
                (target / path).symlink_to(source)

    stage_dir(Path("."))
    subprocess.run(["git", "apply", "--no-index", "--whitespace=nowarn", "-"], cwd=target,
                   input=patch, text=True, check=True)
    if image == "retained128":
        harness = harness.replace('eprintln!("ENTER DERIVATION");', 'crate::probe903::candidate();eprintln!("ENTER DERIVATION");')
        harness = harness.replace('eprintln!("ENTER VERIFICATION");', 'crate::probe903::seen(&bundle); eprintln!("ENTER VERIFICATION");')
        prefix = "\nmod probe903;\n"
    else:
        prefix = '\n#[doc(hidden)] fn trace_opt903()->bool{static ON:std::sync::OnceLock<bool>=std::sync::OnceLock::new();*ON.get_or_init(||std::env::var_os("SEMAPRAX_903_APP_TRACE").is_some())}\n'
    with (target / "src/lib.rs").open("a") as out:
        out.write(prefix + harness)
    return {str(p): hashlib.sha256((target / p).read_bytes().replace(os.fsencode(root), b"@ROOT@")).hexdigest()
            for p in touched}


def run(args, cwd, env, log=None):
    if log is None:
        subprocess.run(args, cwd=cwd, env=env, check=True)
    else:
        with log.open("wb") as out:
            subprocess.run(args, cwd=cwd, env=env, check=True, stdout=out, stderr=subprocess.STDOUT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="clean pinned Git checkout")
    parser.add_argument("debug", type=Path, help="matching external target's debug directory")
    parser.add_argument("work", type=Path, help="fresh external scratch directory")
    parser.add_argument("--prepare-only", action="store_true")
    args = parser.parse_args()
    root, debug, work = map(Path.resolve, (args.source, args.debug, args.work))
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() != REVISION:
        parser.error("supply the pinned checkout at " + REVISION)
    run(["git", "diff", "--quiet", REVISION, "--"], root, os.environ)
    work.mkdir(parents=True, exist_ok=False)
    harness = driver(root)
    config = json.loads((HERE / "compiler.json").read_text())
    receipt = json.loads((HERE / "receipt.json").read_text())
    for path, digest in receipt["fixture_owners"].items():
        assert hashlib.sha256((root / path).read_bytes()).hexdigest() == digest, path
    env = os.environ.copy()
    for key in ["FORCE6", "TARGET903", "ORDER903", "SEMAPRAX_903_APP_TRACE"]:
        env.pop(key, None)
    for image, name in IMAGES.items():
        stage, binary = work / (image + "-src"), work / image
        assert stage_image(root, stage, image, harness) == receipt["patched_sources"][image]
        if args.prepare_only:
            continue
        variables = {"@NAME@": name, "@STAGE@": stage, "@BIN@": binary, "@TMP@": work,
                     "@ROOT@": root, "@DEBUG@": debug}
        rust_env = env | {k: mapped(v, variables) for k, v in config["env"].items()}
        run([mapped(a, variables) for a in config["args"]], root, rust_env)
        if image == "cap64":
            for case in ("catalog", "shift"):
                for tracing in (False, True):
                    label = ("trace-" if tracing else "current-") + case
                    log_env = rust_env | ({"SEMAPRAX_903_APP_TRACE": "1"} if tracing else {})
                    run([binary, case, work / label], root, log_env, work / (label + ".log"))
        else:
            for mode in ("ordinary", "m6"):
                mode_env = rust_env | ({"FORCE6": "1"} if mode == "m6" else {})
                arms = [("none", "baseline")] + [(t, o) for t in ("schedule", "request")
                                                for o in ("intact", "forward", "reverse")]
                for target, order in arms:
                    label = f"{mode}-{target}-{order}"
                    arm_env = mode_env | ({"TARGET903": f"src/{target}.spx", "ORDER903": order}
                                          if target != "none" else {})
                    run([binary, "shift", work / label], root, arm_env, work / (label + ".log"))
    if not args.prepare_only:
        shipping = harness.replace('eprintln!("ENTER VERIFICATION");', 'eprintln!("CANDIDATE {} {}",bundle.candidate_project_revision,bundle.candidate_workspace_revision);')
        (work / "shipping.rs").write_text(shipping)
        # Native library search paths are still needed when linking the public consumer.
        native = [mapped(a, variables) for a in config["args"] if a.startswith("native=")]
        link_args = [arg for path in native for arg in ("-L", path)]
        run(["rustc", "--edition=2021", work / "shipping.rs", "--extern", f"semaprax={debug}/libsemaprax.rlib",
             "-L", f"dependency={debug}/deps", *link_args, "-o", work / "shipping"], root, rust_env)
        run([work / "shipping", "shift", work / "shipping-project"], root, rust_env, work / "ship.log")
        run(["python3", HERE / "check.py", work, work], root, env)


if __name__ == "__main__":
    main()
