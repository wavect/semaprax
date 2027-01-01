"""Check the supplied XLSX reader against Python, one engine at a time."""

import argparse
from io import BytesIO
from pathlib import Path
import shutil
import subprocess
import tempfile
from zipfile import ZipFile
import zlib

from fixtures import rows, workbook

HERE = Path(__file__).resolve().parent
SHEET = "xl/worksheets/sheet1.xml"


def expected(raw, take, chunk):
    selected = rows(raw)
    if selected != [(1, 11), (2, 22)]:
        raise ValueError(f"unexpected independent worksheet {selected}")
    with ZipFile(BytesIO(raw)) as archive:
        info = archive.getinfo(SHEET)
        xml = archive.read(info)
        compressed = info.compress_size
        decoded = len(xml)
    if take:
        # The supplied fixtures have exactly these two real rows. Include
        # read-ahead to the end of the chunk containing the last close tag.
        end = xml.index(b"</row>", xml.index(f'<row r="{take}">'.encode())) + 6
        decoded = min(decoded, (end + chunk - 1) // chunk * chunk)
        if info.compress_type == 0:
            compressed = decoded
        else:
            start = info.header_offset + 30 + len(SHEET)
            decoder = zlib.decompressobj(-15)
            count = 0
            for index in range(compressed):
                count += len(decoder.decompress(raw[start + index : start + index + 1]))
                if count >= decoded:
                    compressed = index + 1
                    break
            else:
                raise ValueError("short reference stream")
    status = 3 if take else 2
    matches = take or len(selected)
    return status * 10**17 + matches * 10**12 + compressed * 10**6 + decoded


def cases(group):
    if group == "faults":
        raw = workbook(1, 0)
        yield "stored-one", raw, 1, 1, 512, expected(raw, 1, 1)
        yield "stored-all", raw, 0, 31, 4096, expected(raw, 0, 31)
        yield "budget", raw, 0, 17, 100, -2
        yield "chunk", raw, 2, 0, 512, -2
        yield "truncated", raw[:-1], 0, 29, 4096, -1
        yield "directory", raw.replace(b"PK\x01\x02", b"xx\x01\x02", 1), 0, 29, 4096, -1
        early = raw.replace(b'<row r="1">', b'<row r="9">')
        yield "bad-first", early, 1, 7, 512, -200
        late = raw.replace(b"<!--xxxx", b"<!--yxxx", 1)
        yield "bad-tail-prefix", late, 2, 11, 512, expected(raw, 2, 11)
        yield "bad-tail-crc", late, 0, 11, 4096, -7
        packed = bytearray(workbook(1))
        with ZipFile(BytesIO(packed)) as archive:
            start = archive.getinfo(SHEET).header_offset + 30 + len(SHEET)
        packed[start] |= 6  # reserved DEFLATE block type
        yield "bad-block", bytes(packed), 1, 1, 512, -6
    else:
        raw = workbook(int(group))
        for take, chunk, limit in ((2, 17, 512), (0, 4093, 999999)):
            yield (
                f"tail-{group}-take-{take}",
                raw,
                take,
                chunk,
                limit,
                expected(raw, take, chunk),
            )


def test_source(group):
    prelude = (HERE / "fixture.spx.in").read_text().split("\n", 1)[1]
    code = [
        'module app.tests;\nuse function @id("app.worksheet.read") from app.worksheet as worksheet;\n',
        prelude,
    ]
    body = []
    for i, (name, raw, take, chunk, limit, want) in enumerate(cases(group), 1):
        if len(raw) > 8192:
            raise ValueError("archive exceeds the test fixture buffer")
        print(f"{i} {name} expected {want}", flush=True)
        code.append(f'''
@id("app.tests.{name}")
fn check_{i}() -> i64
{{
    let hex = str"{raw.hex()}";
    let archive = fixture(str_as_bytes(hex));
    worksheet(bytes_as_slice(archive), {take}, {chunk}, {limit})
}}
''')
        body.append(f"    if failed == 0 && check_{i}() != {want} {{ failed = {i}; }}")
    code.append(
        '\n@id("app.tests.main")\nfn main() -> i64\n{\n    let mut failed = 0;\n'
    )
    code.append("\n".join(body) + "\n    failed\n}\n")
    return "".join(code)


def verify(compiler, engines, groups):
    with tempfile.TemporaryDirectory() as directory:
        project = Path(directory)
        src = project / "src"
        shutil.copytree(HERE / "src", src)
        # Exercise the checkout even with a compiler built before the library edit.
        manifest = (HERE / "semaprax.toml").read_text().split("[dependencies]")[0]
        for module in ("xml", "zip"):
            source = HERE.parents[1] / "std" / module / "src" / f"{module}.spx"
            shutil.copyfile(source, src / source.name)
        sources = ", ".join(f'"src/{p.name}"' for p in sorted(src.glob("*.spx")))
        manifest = "\n".join(
            f"sources = [{sources}]" if line.startswith("sources = ") else line
            for line in manifest.splitlines()
        )
        (project / "semaprax.toml").write_text(manifest)
        for group in groups:
            (src / "tests.spx").write_text(test_source(group))
            for engine in engines:
                options = (
                    ["--max-steps", "160000000"]
                    if engine == "interpreter"
                    else ["--target", engine, "--native-timeout-ms", "30000"]
                )
                print(f"{group} {engine}", flush=True)
                subprocess.run(
                    [compiler, "test", project, *options], check=True, timeout=240
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler")
    parser.add_argument(
        "--engine", choices=["interpreter", "native", "wasm"], action="append"
    )
    parser.add_argument("--group", choices=["faults", "68", "136"], action="append")
    args = parser.parse_args()
    verify(
        args.compiler,
        args.engine or ["interpreter", "native", "wasm"],
        args.group or ["faults", "68", "136"],
    )
