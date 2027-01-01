"""Accept only the demo's single successful Android UI hierarchy."""

import sys
import xml.etree.ElementTree as ET

try:
    root = ET.parse(sys.stdin).getroot()
    if root.tag != "hierarchy":
        raise ValueError("unexpected hierarchy root")
    nodes = list(root.iter())
    if any(
        "Binding check failed" in value
        for node in nodes
        for value in node.attrib.values()
    ):
        raise ValueError("binding failure visible")
    if any("Binding check failed" in text for text in root.itertext()):
        raise ValueError("binding failure visible")
    matches = [node for node in nodes if node.get("text") == "Ticket 2 complete"]
    if len(matches) != 1 or matches[0].tag != "node":
        raise ValueError("expected one success node")
    if (
        matches[0].get("class") != "android.widget.TextView"
        or matches[0].get("package") != "dev.semaprax.demo"
    ):
        raise ValueError("unexpected success node")
except (ET.ParseError, ValueError):
    sys.exit(1)
