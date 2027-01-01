"""Deterministic, minimal XLSX fixtures and an independent worksheet reader."""

from io import BytesIO
from xml.etree import ElementTree
from zipfile import ZipFile, ZipInfo


_SPREADSHEET_NS = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
_SHEET = "xl/worksheets/sheet1.xml"
_PARTS = (
    (
        "[Content_Types].xml",
        b'<?xml version="1.0" encoding="UTF-8"?>'
        b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        b'<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        b'<Default Extension="xml" ContentType="application/xml"/>'
        b'<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        b'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
        b"</Types>",
    ),
    (
        "_rels/.rels",
        b'<?xml version="1.0" encoding="UTF-8"?>'
        b'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        b'<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
        b"</Relationships>",
    ),
    (
        "xl/workbook.xml",
        b'<?xml version="1.0" encoding="UTF-8"?>'
        b'<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
        b'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
        b'<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>',
    ),
    (
        "xl/_rels/workbook.xml.rels",
        b'<?xml version="1.0" encoding="UTF-8"?>'
        b'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        b'<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
        b"</Relationships>",
    ),
)


def workbook(tail: int, method: int = 8) -> bytes:
    """Return an XLSX with two numeric rows and *tail* 1024-byte comment chunks."""
    if tail < 0:
        raise ValueError("tail must be non-negative")
    sheet = (
        b'<?xml version="1.0" encoding="UTF-8"?>'
        b'<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        b'<sheetData><!-- <row r="999"><c r="A999"><v>99</v></c></row> -->'
        b'<row r="1"><c r="A1"><v>11</v></c></row>'
        b'<row r="2"><c r="A2"><v>22</v></c></row>'
        b"</sheetData>" + (b"<!--" + b"x" * 1017 + b"-->") * tail + b"</worksheet>"
    )
    output = BytesIO()
    with ZipFile(output, "w") as archive:
        for name, contents in (*_PARTS, (_SHEET, sheet)):
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = method
            archive.writestr(info, contents)
    return output.getvalue()


def rows(archive: bytes) -> list[tuple[int, int]]:
    """Read row numbers and numeric column-A values through independent parsers."""
    with ZipFile(BytesIO(archive)) as zipped:
        root = ElementTree.fromstring(zipped.read(_SHEET))
    ns = {"s": _SPREADSHEET_NS}
    result = []
    for row in root.findall("s:sheetData/s:row", ns):
        number = int(row.attrib["r"])
        cell = row.find(f's:c[@r="A{number}"]/s:v', ns)
        if cell is None or cell.text is None:
            raise ValueError(f"missing numeric column A in row {number}")
        result.append((number, int(cell.text)))
    return result
