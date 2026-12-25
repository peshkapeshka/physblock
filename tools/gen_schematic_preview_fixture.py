#!/usr/bin/env python3
"""Write a tiny disposable schematic MODEL/outline fixture; no game connection."""
import argparse
import gzip
from pathlib import Path
import struct


def string(value):
    data = value.encode("ascii")
    return struct.pack(">H", len(data)) + data


def field(kind, name, data):
    return bytes([kind]) + string(name) + data


def ints(values):
    return struct.pack(">i", len(values)) + b"".join(struct.pack(">i", v) for v in values)


def compound(*fields):
    return b"".join(fields) + b"\x00"


def list_of(kind, values):
    return bytes([kind]) + struct.pack(">i", len(values)) + b"".join(values)


def build_fixture():
    palette = [
        ("minecraft:oak_slab", {"type": "bottom", "waterlogged": "false"}),
        ("minecraft:oak_slab", {"type": "top", "waterlogged": "false"}),
        ("minecraft:oak_stairs", {"facing": "north", "half": "bottom",
                                  "shape": "straight", "waterlogged": "false"}),
        ("minecraft:oak_log", {"axis": "x"}),
        ("create:brass_block", {}),
        ("create:cardboard_block", {"axis": "x"}),
        ("minecraft:glass", {}),
        ("create:copycat_panel", {"facing": "south", "waterlogged": "false"}),
        ("minecraft:stone", {}),
        ("minecraft:oak_slab", {"type": "bottom", "waterlogged": "true"}),
        ("minecraft:air", {}),
    ]
    positions = [
        (0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 0, 1), (1, 0, 1), (2, 0, 1),
        (0, 1, 0), (1, 1, 0), (2, 1, 0), (1, 1, 1), (2, 1, 1),
    ]
    entries = []
    for id, props in palette:
        fields = [field(8, "Name", string(id))]
        if props:
            fields.append(field(10, "Properties",
                                compound(*(field(8, k, string(v)) for k, v in sorted(props.items())))))
        entries.append(compound(*fields))
    blocks = [
        compound(field(11, "pos", ints(p)), field(3, "state", struct.pack(">i", i)))
        for i, p in enumerate(positions)
    ]
    return field(10, "", compound(
        field(3, "DataVersion", struct.pack(">i", 3955)),
        field(11, "size", ints((3, 2, 2))),
        field(9, "palette", list_of(10, entries)),
        field(9, "blocks", list_of(10, blocks)),
        field(9, "entities", list_of(10, [])),
    ))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    # Never replace a user's existing schematic.
    with a.output.open("xb") as f:
        f.write(gzip.compress(build_fixture(), mtime=0))
