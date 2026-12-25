#!/usr/bin/env python3
"""Generate a read-only, deterministic Create visual fixture manifest.

Output positions are relative grid slots, never commands or world writes.
Pass the exact hmod and its matching native asset export for cooked evidence;
a checkout-only result is a candidate, not a claim about a launched instance.
"""
import argparse
from collections import Counter
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import tomllib
from zipfile import ZipFile

from gen_decor import ROOT, blocks
from gen_sliding_doors import DOORS

COLORS = ("white orange magenta light_blue yellow lime pink gray light_gray cyan "
          "purple blue brown green red black").split()
CLOTHS = {c + "_table_cloth" for c in [*COLORS, "andesite", "brass", "copper"]}
SEATS = {c + "_seat" for c in COLORS}
SCAFFOLDS = {m + "_scaffolding" for m in ("andesite", "brass", "copper")}
DYNAMIC = {"copycat_panel", "copycat_step", "copycat_bars", "metal_girder_encased_shaft",
           "placard", "desk_bell", "peculiar_bell", "haunted_bell", "cuckoo_clock",
           "mysterious_cuckoo_clock", *(d + "_door" for d in DOORS)}
IDS = sorted(set(dict(blocks())) | SCAFFOLDS | CLOTHS | SEATS | DYNAMIC |
             {"copycat_base", "metal_girder", "rose_quartz_lamp"})



def emit(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def archive_layers(stack, manifest, store):
    layers = []
    for dep in manifest["jar"]:
        path = store / (dep["sha512"] + ".jar")
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha512").hexdigest() != dep["sha512"]:
                raise ValueError(f"Archive failed SHA-512 validation: {dep['id']}")
        z = stack.enter_context(ZipFile(path))
        layers.append((dep["id"], z, set(z.namelist())))
    return layers


def path_for(name, what):
    return f"assets/create/{what}/{name}.json"


def read_effective(path, layers, package, package_paths, cache, where):
    if package and path in package_paths:
        return "package", package.read(path)
    if not package and (where / path).is_file():
        return "checkout", (where / path).read_bytes()
    for label, z, paths in reversed(layers):
        if path in paths:
            return "jar:" + label, z.read(path)
    if (cache / path).is_file():
        return "prepared", (cache / path).read_bytes()
    return "missing", None


def when(cond, state):
    if isinstance(cond, list):
        return all(when(x, state) for x in cond)
    if "AND" in cond:
        return all(when(x, state) for x in cond["AND"])
    if "OR" in cond:
        return any(when(x, state) for x in cond["OR"])
    return all(any((state.get(k) == term.removeprefix("!")) != term.startswith("!")
                   for term in terms.split("|")) for k, terms in cond.items())


def model_choice(doc, state):
    if doc is None:
        return None
    flat = lambda a: [a] if isinstance(a, dict) else list(a)
    variants = [v for k, v in doc.get("variants", {}).items() if
                all(state.get(n) == p for n, p in
                    (piece.split("=", 1) for piece in k.split(",") if piece))]
    if len(variants) > 1:
        raise ValueError(f"ambiguous matching variants for {state}")
    if variants:
        return [flat(variants[0])]
    return [flat(p["apply"]) for p in doc.get("multipart", []) if when(p.get("when", {}), state)]


def context(name):
    if name in SCAFFOLDS:
        return "blocked_exact_climb_collision"
    if name in DYNAMIC:
        return "block_entity_camera_fixture"
    if name in CLOTHS:
        return "cull_corner_fixture"
    if name in SEATS:
        return "static_plus_seated_pose_fixture"
    if any(x in name for x in ("_window", "_glass", "layered_", "_pillar", "_shingle", "_tile")):
        return "static_and_join_separately"
    return "static_world_and_inventory"


def stage_slot(index):
    # 6x4 cases/page, three empty cells between cells. No absolute coordinates.
    return [index // 24, 4 * (index % 6), 4 * ((index // 6) % 4)]


def row_for(name, layer, raw, source, runtime, ids, facts, cases):
    labels = context(name)
    row = {
        "id": "create:" + name, "pass": labels, "game_status": "not_tested",
        "blockstate_origin": layer, "actual_blockstate_sha256": digest(raw) if raw else None,
        "original_blockstate_sha256": digest(source) if source else None,
        "state_count": len(runtime), "display_cases": [],
    }
    if name in SCAFFOLDS:
        if runtime:
            raise ValueError(f"Unexpected scaffold registration: {name}. Re-evaluate exact collision.")
        return row
    if not runtime or ids is None or raw is None:
        raise ValueError(f"Missing a native/resource counterpart for {name}")
    raw_doc, orig_doc = json.loads(raw), json.loads(source) if source else None
    if len(runtime) != len(ids["states"]) or ids["default"] not in ids["states"]:
        raise ValueError(f"Inconsistent native state metadata: {name}")
    ordered = sorted(zip(ids["states"], runtime),
                     key=lambda n: (n[0] != ids["default"], emit(n[1])))
    default_id, default = ordered[0]
    grouped = {}
    props = {native: set(state.items()) for native, state in ordered}
    for native, state in ordered:
        record = facts[native][4]
        if record["id"] != "create:" + name or record.get("properties", {}) != state:
            raise ValueError(f"Numeric state table mismatch: {name} {native} {state}")
    for native, state in ordered:
        here, original = model_choice(raw_doc, state), model_choice(orig_doc, state)
        if not here and original:
            raise ValueError(f"Native blockstate has no model for an original-visible state: {name} {state}")
        # Keep exact gameplay geometry options, although many choose identical art:
        # Water has its own render pass; the rest are grouped by actual model routes.
        water = state.get("waterlogged") == "true"
        key = emit([here, original, water])
        bundle = grouped.get(key)
        if bundle is None:
            bundle = {
                "native_id": native,
                "state": state,
                "is_default": native == default_id,
                "effective_models": here,
                "original_models": original,
                "role": "context_needed" if water or labels != "static_world_and_inventory" else "static",
                "equivalent_states": [],
            }
            if not here:
                bundle["role"] = "source_has_no_geometry"
            grouped[key] = bundle
        else:
            bundle["equivalent_states"].append(native)
    # The middle pass probes one witness for every non-default property value
    # without requesting every wall/beam combination at once. A rare debug
    # state with no geometry isn't staged. Do not call these witnesses complete.
    pending = set().union(*(props[i] for i, _ in ordered)) - set(default.items())
    selections = set()
    for bundle in grouped.values():
        if bundle["role"] == "source_has_no_geometry":
            continue
        wanted = props[bundle["native_id"]] & pending
        if wanted:
            pending.difference_update(wanted)
            selections.add(bundle["native_id"])
    for case_nr, bundle in enumerate(grouped.values()):
        # One representative per model-selection group. All omitted numeric IDs
        # remain visible in its equivalents and are not called game-tested.
        bundle["case_id"] = f"{name}/{case_nr:03d}"
        if bundle["is_default"]:
            bundle["representative_slot"] = stage_slot(cases[0])
            cases[0] += 1
        else:
            bundle["variant_slot"] = stage_slot(cases[1])
            cases[1] += 1
            if bundle["native_id"] in selections:
                bundle["property_probe_slot"] = stage_slot(cases[2])
                cases[2] += 1
        row["display_cases"].append(bundle)
    row["setup_hints"] = {
        "static_world_and_inventory": ["ordinary_world_block", "inventory_item_if_registered"],
        "static_and_join_separately": ["single", "same_type_adjacent", "different_type_adjacent", "rotated_or_wet_if_supported"],
        "block_entity_camera_fixture": ["before_action", "actual_activation", "moving_frame", "settled_frame"],
        "static_plus_seated_pose_fixture": ["empty", "ordinary_sit", "ordinary_dismount"],
        "cull_corner_fixture": ["single", "same_color_pair", "different_color_pair", "opaque_block_side"],
    }[labels]
    if name in CLOTHS:
        row["setup_hints"] += ["configured_price_ingot_or_block", "price_face_blocked",
                               "camera_distance_31_and_33"]
    return row


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--cache", type=Path, required=True)
    cli.add_argument("--jar-store", type=Path, required=True)
    cli.add_argument("--package", type=Path)
    cli.add_argument("--checkout", type=Path, default=ROOT)
    cli.add_argument("--out", type=Path, required=True, help="scratch JSON/JSONL file, not a world")
    args = cli.parse_args()
    states = json.loads((args.cache / "model-states.json").read_bytes())
    native = json.loads((args.cache / "render-definitions.json").read_bytes())
    facts_file = (args.cache / "facts.json").read_bytes()
    facts = json.loads(facts_file)["states"]
    manifest = tomllib.loads((args.checkout / "horizon-mod.toml").read_text())
    count = [0, 0, 0]
    with ExitStack() as stack:
        layers = archive_layers(stack, manifest, args.jar_store)
        jar = next(z for label, z, _ in layers if label == "create")
        jars = set(jar.namelist())
        package = stack.enter_context(ZipFile(args.package)) if args.package else None
        paths = set(package.namelist()) if package else set()
        records = []
        for name in IDS:
            path = path_for(name, "blockstates")
            layer, raw = read_effective(path, layers, package, paths, args.cache, args.checkout)
            source = jar.read(path) if path in jars else None
            row = row_for(name, layer, raw, source, states.get("create:" + name, {}).get("states", []),
                          native.get("create:" + name), facts, count)
            if row["state_count"]:
                p, data = read_effective(path_for(name, "items"), layers, package, paths,
                                         args.cache, args.checkout)
                row["inventory_definition"] = {
                    "origin": p, "sha256": digest(data) if data else None,
                    "status": "not_tested" if data else "internal_or_missing",
                }
            records.append(row)
    meta = {
        "scope": "preview/testing input only; ordinal slots are not world coordinates",
        "input": "exact_package" if args.package else "checkout_native_cache",
        "asset_layer_policy": "vanilla-prepared, dependent jars, then own mod; user packs not applied",
        "native_state_table_sha256": digest((args.cache / "model-states.json").read_bytes()),
        "native_render_table_sha256": digest((args.cache / "render-definitions.json").read_bytes()),
        "native_facts_table_sha256": digest(facts_file),
        "jar_digests": {dep["id"]: dep["sha512"] for dep in manifest["jar"]},
        "count": len(records),
        "representative_slots": count[0], "variant_slots": count[1], "property_probe_slots": count[2],
        "game_status": "not_run",
    }
    args.out.write_text("\n".join(emit(row) for row in [meta, *records]) + "\n")
    print(f"{len(records)} IDs; {sum(r['state_count'] for r in records)} native states; "
          f"{count[0]} representative slots, {count[2]} property probes and {count[1]} variant groups. "
          f"Groups: {dict(sorted(Counter(r['pass'] for r in records).items()))}. No game run.")


if __name__ == "__main__":
    main()
