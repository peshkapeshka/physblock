#!/usr/bin/env python3
"""Generate the original Create 6.0.10 progression data, never recipe unlocks."""
import argparse
import json
from pathlib import Path
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
PREFIX = "data/create/advancement/"
OUT = ROOT / PREFIX


def progression(jar: Path) -> dict[str, bytes]:
    with ZipFile(jar) as source:
        files = {
            Path(name).name: source.read(name)
            for name in source.namelist()
            if name.startswith(PREFIX) and name.count("/") == 3 and name.endswith(".json")
        }
    definitions = {
        f"create:{name.removesuffix('.json')}": json.loads(blob)
        for name, blob in files.items()
    }
    if len(definitions) != 102:
        raise ValueError(f"expected 102 Create 6.0.10 progression definitions, got {len(definitions)}")
    inventory_count = 0
    inventory_criteria_count = 0
    for id_, definition in definitions.items():
        criteria = definition["criteria"]
        if not criteria or set().union(*map(set, definition["requirements"])) != set(criteria):
            raise ValueError(f"unreachable or empty original criterion: {id_}")
        if "rewards" in definition:
            raise ValueError(f"unexpected reward in progression: {id_}")
        chain = {id_}
        node = id_
        while (node := definitions[node].get("parent")) is not None:
            if node in chain:
                raise ValueError(f"parent cycle: {id_}")
            chain.add(node)
        if "create:root" not in chain:
            raise ValueError(f"orphan original progression: {id_}")
        if all(c["trigger"] == "minecraft:inventory_changed" for c in criteria.values()):
            inventory_count += 1
            inventory_criteria_count += len(criteria)
        elif any(c["trigger"] != f"{id_}_builtin" or c.get("conditions") for c in criteria.values()):
            raise ValueError(f"unexpected custom builtin trigger: {id_}")
        else:
            # Horizon 26.4 знает только свои триггеры: критерий выдаёт src/advancements.rs.
            text = files[id_.removeprefix("create:") + ".json"]
            files[id_.removeprefix("create:") + ".json"] = text.replace(f"{id_}_builtin".encode(), b"minecraft:impossible")
    if (inventory_count, inventory_criteria_count) != (12, 13):
        raise ValueError("expected 12 originals with 13 vanilla inventory criteria")
    return files


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jar", type=Path, help="Create 6.0.10 JAR or its matching sources JAR")
    parser.add_argument("--check", action="store_true", help="compare without writing any data")
    args = parser.parse_args()
    records = progression(args.jar)
    if args.check:
        actual = {p.name: p.read_bytes() for p in OUT.glob("*.json")}
        if actual != records:
            raise SystemExit("top-level progression definitions differ from the original jar")
    else:
        OUT.mkdir(parents=True, exist_ok=True)
        for name, content in records.items():
            (OUT / name).write_bytes(content)
    print("102 original Create advancements: 12 inventory (13 criteria), 90 named event triggers")


if __name__ == "__main__":
    main()
