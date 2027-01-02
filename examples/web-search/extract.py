"""Bounded extraction of title, text and links from one untrusted HTML page.

Pure function of its arguments: no network, files, subresources or execution.
Page text is returned as inert data, including text that looks like
instructions. A returned link carries no authority to fetch it.
"""

import re
from html import unescape
from html.parser import HTMLParser
from urllib.parse import quote, urljoin, urlsplit, urlunsplit

MAX_INPUT_BYTES = 65_536
MAX_TITLE_CHARS = 256
MAX_TEXT_CHARS = 8_192
MAX_LINKS = 32
MAX_LINK_CHARS = 2_048

# Elements whose contents are never page text.
_OPAQUE = frozenset({"iframe", "script", "style"})
_BLOCK = frozenset(
    """address article aside blockquote body br caption center dd details
    dialog dir div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5
    h6 head header hgroup hr html legend li main menu nav ol optgroup option p
    pre search section select summary table tbody textarea tfoot thead tr
    ul""".split()
)
_CELL = frozenset({"td", "th"})
# A start tag from this set ends a title whose end tag is missing.
_ENDS_TITLE = _BLOCK | _OPAQUE | {"base", "link", "meta", "template"}

_SPACE = re.compile(r"\s+")
# html.unescape uses int(), which rejects very long digit strings. Any such
# reference is replaced by one that is just out of range.
_HUGE_REFERENCE = re.compile(r"&#[0-9]{600,}")
_URL_SAFE = "%/:?#[]@!$&'()*+,;=~"


def _canonical(url: str) -> str | None:
    """Return an absolute ASCII http(s) URL without fragment, or None."""
    if "\\" in url:  # Browsers and urllib disagree about where the host ends.
        return None
    try:
        parts = urlsplit(url)
        host, _ = parts.hostname, parts.port  # .port validates the port
    except ValueError:
        return None
    netloc = parts.netloc
    if (
        parts.scheme not in ("http", "https")
        or not host
        or "@" in netloc
        or not netloc.isascii()
        or not netloc.isprintable()
        or " " in netloc
    ):
        return None
    return urlunsplit(
        (
            parts.scheme,
            netloc.lower(),
            quote(parts.path or "/", safe=_URL_SAFE),
            quote(parts.query, safe=_URL_SAFE),
            "",
        )
    )


class _Extractor(HTMLParser):
    # Python 3.13 patch releases differ on which elements hold raw text. Pin
    # the set so that replay does not depend on the patch release.
    CDATA_CONTENT_ELEMENTS = ("script", "style")
    RCDATA_CONTENT_ELEMENTS = ()

    def __init__(self, base: str) -> None:
        super().__init__(convert_charrefs=True)
        self.base = base
        self.title: list[str] = []
        self.text: list[str] = []
        self.links: list[str] = []
        self.links_truncated = False
        self.in_title = False
        self.title_done = False
        self.opaque: str | None = None
        self.templates = 0

    def parse_marked_section(self, i: int, report: int = 1) -> int:
        # HTML treats "<![...>" as a comment up to the next ">". The inherited
        # method raises AssertionError on unknown section names.
        end = self.rawdata.find(">", i + 3)
        return end + 1 if end >= 0 else -1

    def handle_startendtag(self, tag, attrs) -> None:
        # HTML ignores the slash in "<script/>" and "<p/>". A self-closed title
        # is an empty one, usually from inline SVG.
        if tag != "title":
            self.handle_starttag(tag, attrs)

    def handle_starttag(self, tag, attrs) -> None:
        if self.opaque is not None:
            return
        if tag in _ENDS_TITLE:
            self._end_title()
        if tag in _OPAQUE:
            self.opaque = tag
        elif tag == "template":
            self.templates += 1
        elif self.templates:
            return
        elif tag == "title":
            self.in_title = True
        elif tag in _BLOCK:
            self.text.append("\n")
        elif tag in _CELL:
            self.text.append(" ")
        elif tag in ("a", "area"):
            # The first of several duplicate attributes wins in HTML.
            href = next((v for k, v in attrs if k == "href"), None)
            if href is not None:
                self._add_link(href)

    def handle_endtag(self, tag) -> None:
        if self.opaque is not None:
            if tag == self.opaque:
                self.opaque = None
        elif tag == "template":
            self.templates = max(0, self.templates - 1)
        elif self.templates:
            return
        elif tag == "title":
            self._end_title()
        elif tag in _BLOCK:
            self.text.append("\n")

    def handle_data(self, data) -> None:
        if self.opaque is not None or self.templates:
            return
        if not self.in_title:
            # Only block boundaries produce newlines.
            self.text.append(_SPACE.sub(" ", data))
        elif not self.title_done:
            self.title.append(data)

    def _end_title(self) -> None:
        if self.in_title:
            self.in_title = False
            self.title_done = any(part.strip() for part in self.title)

    def _add_link(self, href: str) -> None:
        if self.links_truncated and len(self.links) == MAX_LINKS:
            return
        try:
            url = _canonical(urljoin(self.base, href.strip()))
        except ValueError:
            return
        if url is None or url in self.links:
            return
        if len(url) > MAX_LINK_CHARS or len(self.links) == MAX_LINKS:
            self.links_truncated = True
            return
        self.links.append(url)

    def run(self, source: str) -> None:
        # feed() stops at the first construct that never ends. close() would
        # instead retry from each later "<", which is quadratic on input such
        # as repeated "<!--", so the tail is settled here. Like a browser at
        # end of file, this drops an unfinished tag or comment.
        self.feed(source)
        tail = self.rawdata
        if tail == "<" or not tail.startswith("<"):
            self.handle_data(unescape(tail))


def extract(data: bytes, final_url: str) -> dict:
    """Extract bounded content from a decompressed UTF-8 HTML page or fragment.

    Links resolve against final_url; <base> is ignored. "truncated" reports
    that a title, text, link-count or link-length cap dropped content. Raises
    ValueError for oversized or non-UTF-8 data and for an unusable final_url.
    """
    if len(data) > MAX_INPUT_BYTES:
        raise ValueError("HTML input exceeds 65536 bytes")
    base = _canonical(final_url)
    if base is None or len(base) > MAX_LINK_CHARS:
        raise ValueError("final URL is not a bounded absolute http(s) URL")
    try:
        source = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise ValueError("HTML input is not valid UTF-8") from None

    parser = _Extractor(base)
    parser.run(_HUGE_REFERENCE.sub("&#1114112", source))

    title = " ".join("".join(parser.title).split())
    lines = (" ".join(line.split()) for line in "".join(parser.text).split("\n"))
    text = "\n".join(line for line in lines if line)
    return {
        "title": title[:MAX_TITLE_CHARS],
        "text": text[:MAX_TEXT_CHARS],
        "links": parser.links,
        "truncated": parser.links_truncated
        or len(title) > MAX_TITLE_CHARS
        or len(text) > MAX_TEXT_CHARS,
    }
