#!/usr/bin/env python3
"""Offline static visual coverage matrix for the Create 6.0.10 decorative palette.

Mirror the pinned Horizon default asset stack: prepared/generated base, then the
original Create jar, then the mod's raw resources. A file in the prepared cache
is NOT necessarily the model in play. Player-added resource packs and pixels
from the running renderer are deliberately not claimed by this audit.
"""
import argparse
from collections import Counter
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import tomllib
from zipfile import ZipFile

from gen_decor import DEFAULT_JAR, ROOT, STONES, WINDOWS, blocks
from gen_sliding_doors import DOORS

EXTRA = {
    "copycat_base", "copycat_bars", "copycat_panel", "copycat_step",
    "metal_girder", "metal_girder_encased_shaft", "rose_quartz_lamp",
    "placard", "desk_bell", "peculiar_bell", "haunted_bell",
    "cuckoo_clock", "mysterious_cuckoo_clock",
    *(name + "_door" for name in DOORS),
}
SCAFFOLDING = {f"{m}_scaffolding" for m in ("andesite", "brass", "copper")}
DYNAMIC = EXTRA - {"copycat_base", "copycat_bars", "rose_quartz_lamp", "metal_girder"}
PALETTE = set(dict(blocks()))
WINDOW_ROOTS = {"tiled_glass", "framed_glass", "vertical_framed_glass", "horizontal_framed_glass"}
MATERIAL_ERAS = {f"{wood}_window" for wood in WINDOWS} | WINDOW_ROOTS


def resource(name, folder, ext):
    namespace, _, short = name.partition(":")
    if not short:
        namespace, short = "minecraft", namespace
    return f"assets/{namespace}/{folder}/{short}{ext}"


def refs(node):
    if isinstance(node, list):
        for entry in node:
            yield from refs(entry)
    elif isinstance(node, dict):
        for key, value in node.items():
            if key == "model" and isinstance(value, str):
                yield value
            else:
                yield from refs(value)


def condition(when, state):
    if isinstance(when, list):
        return all(condition(x, state) for x in when)
    if "AND" in when:
        return all(condition(x, state) for x in when["AND"])
    if "OR" in when:
        return any(condition(x, state) for x in when["OR"])
    return all(any((state.get(p) == v.removeprefix("!")) != v.startswith("!")
                   for v in value.split("|")) for p, value in when.items())


def selection(doc, state, problems):
    matches = [
        v for key, v in doc.get("variants", {}).items()
        if all(state.get(k) == value for k, value in
               (piece.split("=", 1) for piece in key.split(",") if piece))
    ]
    if len(matches) > 1:
        problems.add("overlapping_variant_selectors")
    if matches:
        return matches
    return [part["apply"] for part in doc.get("multipart", [])
            if condition(part.get("when", {}), state)]


def needs_context(name):
    # These are known Create texture behaviors, not a claim that every tile is wrong.
    unpane = name.removesuffix("_pane")
    return ("_copper_shingle" in "_" + name or "_copper_tile" in "_" + name
            or unpane in MATERIAL_ERAS or name in {s + "_pillar" for s in STONES}
            or name.startswith("layered_")
            or name in {"rose_quartz_block", "rose_quartz_tiles", "framed_glass_trapdoor",
                        "train_trapdoor", "rose_quartz_lamp", "metal_girder",
                        "metal_girder_encased_shaft", "copycat_panel", "copycat_step", *DYNAMIC})



class Resolver:
    def __init__(self, jar, cache, package, layers):
        self.jar, self.cache, self.package = jar, cache, package
        self.files = set(jar.namelist())
        self.layers = [(other, set(other.namelist()), label) for other, label in reversed(layers)]
        self.package_files = set(package.namelist()) if package else set()
        self.reads = {}

    def read(self, path):
        if path not in self.reads:
            if self.package and path in self.package_files:
                val = self.package.read(path), "mod"
            elif not self.package and (ROOT / path).is_file():
                val = (ROOT / path).read_bytes(), "mod"
            elif (source := next(((z, label) for z, paths, label in self.layers if path in paths), None)):
                val = source[0].read(path), source[1]
            elif (self.cache / path).is_file():
                val = (self.cache / path).read_bytes(), "prepared"
            else:
                val = None, "missing"
            self.reads[path] = val
        return self.reads[path]

    def doc(self, path):
        content, origin = self.read(path)
        return (json.loads(content) if content else None), origin

    def text(self, lang, key):
        path = f"assets/create/lang/{lang}.json"
        original = json.loads(self.jar.read(path)).get(key)
        final, _ = self.doc(path)
        return original, (final or {}).get(key, original)  # language layers merge by key

    def model(self, name, problems):
        # NeoForge's art is read from the external jar only. Track explicit parent
        # chains + even the texture aliases used by the original baked geometry.
        target = name
        models = []
        textures = {}
        elements = None
        while target not in ("builtin/generated", "builtin/entity",
                             "minecraft:builtin/generated", "minecraft:builtin/entity"):
            path = resource(target, "models", ".json")
            if path in models:
                problems.add("model_cycle:" + target)
                break
            models.append(path)
            doc, _ = self.doc(path)
            if doc is None:
                problems.add("missing_model:" + target)
                break
            if elements is None:
                elements = doc.get("elements")
            for key, value in doc.get("textures", {}).items():
                textures.setdefault(key, value)
            if "loader" in doc:
                # Custom baked model loaders do not become available from a JSON copy.
                problems.add("model_loader:" + doc["loader"])
            target = doc.get("parent")
            if not target:
                break
        wanted = {f["texture"] for e in elements or [] for f in e.get("faces", {}).values()
                  if isinstance(f.get("texture"), str)}
        # Flat item pictures and particles never have model elements of their own.
        wanted.update("#" + key for key in textures if key == "particle" or key.startswith("layer"))
        if not wanted and elements is None:
            wanted.update(v for v in textures.values() if not v.startswith("#"))
        sprites = set()
        for s in wanted:
            seen = set()
            while s.startswith("#"):
                if s in seen or s[1:] not in textures:
                    problems.add("unresolved_texture:" + name + ":" + s)
                    break
                seen.add(s)
                s = textures[s[1:]]
            if s.startswith("#") or s in ("minecraft:missingno", "missingno"):
                # The engine supplies the checker sprite, not an image file. The source
                # copycat item model uses it for a particle texture, unrelated to faces.
                continue
            p = resource(s, "textures", ".png")
            sprites.add(p)
            data, _ = self.read(p)
            if data is None:
                problems.add("missing_sprite:" + s)
            elif not data.startswith(b"\x89PNG\r\n\x1a\n"):
                problems.add("non_png_sprite:" + s)
        return models, sprites

    def dynamic(self, name):
        if name.endswith("_door") and name.removesuffix("_door") in DOORS:
            two = ("fold_left", "fold_right") if DOORS[name.removesuffix("_door")][2] else ("block_bottom", "block_top")
            return [f"create:block/{name}/{v}" for v in two]
        if name in ("copycat_step", "copycat_panel"):
            return [f"create:block/copycat_panel/{v}" for v in ("bars", "bars_vertical")]
        return []


def audit(resolver, states):
    out = []
    for name in sorted(PALETTE | EXTRA | SCAFFOLDING):
        ident = "create:" + name
        decl, _ = resolver.doc("data/create/horizon/block/" + name + ".json")
        runtime = states.get(ident, {}).get("states", [])
        source_path = resource(ident, "blockstates", ".json")
        effective, origin = resolver.doc(source_path)
        source = json.loads(resolver.jar.read(source_path)) if source_path in resolver.files else None
        status = {
            "id": ident, "state_count": len(runtime), "blockstate_from": origin,
            "relations": [], "model_refs": [], "texture_count": 0,
            "game_and_schematic": "not_verified",
        }
        if name in SCAFFOLDING:
            status["relations"] = ["engine_blocked_collision_climb_and_placement"]
            out.append(status)
            continue
        issues = set()
        if effective is None or not runtime or decl is None:
            issues.add("missing_native_or_resource_registration")
        if effective == source:
            status["relations"].append("original_state_routes")
        else:
            status["relations"].append("intentional_raw_override_review" if origin == "mod"
                                       else "unexpected_non_original_blockstate")
        if needs_context(name):
            status["relations"].append("context_or_special_pass_not_verified")
        if name in DYNAMIC:
            status["relations"].append("block_entity_render_not_verified")

        no_face = []
        if effective:
            for st in runtime:
                if selection(effective, st, issues):
                    continue
                # Original walls can have an all-disconnected up=false state with no
                # elements when artificially written. Native wall update uses a post.
                if name.endswith("_wall") and source == effective and st.get("up") == "false" and all(
                        st.get(v) == "none" for v in ("north", "east", "south", "west")):
                    no_face.append(st)
                    continue
                issues.add("unmatched_state:" + json.dumps(st, sort_keys=True))
        if no_face:
            status["unreachable_no_post_wall_states"] = len(no_face)

        models = set(refs(effective or {}))
        models.update(resolver.dynamic(name))
        if decl and decl.get("item", True):
            item, owner = resolver.doc(resource(ident, "items", ".json"))
            status["item_from"] = owner
            if item is None:
                issues.add("missing_item_model_dispatch")
            elif (item.get("model", {}).get("model") != "create:item/" + name
                    and name in PALETTE):
                issues.add("non_original_palette_item_root")
            models.update(refs(item or {}))
        sprites = set()
        for model in sorted(models):
            _, used = resolver.model(model, issues)
            sprites.update(used)
        status["model_refs"] = sorted(models)
        status["texture_count"] = len(sprites)
        status["resource_status"] = sorted(issues) if issues else ["resolved_asset_references"]
        if name not in {"copycat_bars", "copycat_base"}:
            status["name_status"] = {}
            for lang in ("en_us", "ru_ru"):
                a, b = resolver.text(lang, "block.create." + name)
                status["name_status"][lang] = ("match" if a and a == b else
                                              "override" if b else "missing")
        out.append(status)
    return out


def audit_bar_buckets(jar):
    # Check the source asset contract used by bars_cull_bucket, not a copied mesh.
    # An uncullable sheet is parallel to its plane. Paired strips' own cullface
    # is entirely recoverable from the edge geometry, including the inward face.
    dirs = ("west", "down", "north"), ("east", "up", "south")
    axes = {v: i for row in dirs for i, v in enumerate(row)}
    for model, panel_axis in (("bars", 2), ("bars_vertical", 1)):
        data = json.loads(jar.read(f"assets/create/models/block/copycat_panel/{model}.json"))
        for el in data["elements"]:
            for face, cfg in el["faces"].items():
                axis = axes[face]
                plane = el["from" if face in dirs[0] else "to"][axis] / 16
                bucket = None if axis == panel_axis else (
                    dirs[0][axis] if plane < .004 else dirs[1][axis] if plane > .996 else None)
                assert bucket == cfg.get("cullface"), (model, face, plane, cfg)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--cache", type=Path, required=True)
    layer_sources = p.add_mutually_exclusive_group()
    layer_sources.add_argument("--jar", type=Path, default=DEFAULT_JAR,
                               help="Audit original Create only, without add-on jar layers")
    layer_sources.add_argument("--jar-store", type=Path,
                               help="Use and checksum all exact launcher jar dependencies")
    p.add_argument("--package", type=Path, help="Optional exact hmod; otherwise use checkout")
    p.add_argument("--json", type=Path, help="Optional machine-readable state/asset results")
    args = p.parse_args()
    states = json.loads((args.cache / "model-states.json").read_bytes())
    with ExitStack() as stack:
        layers = []
        if args.jar_store:
            manifest = tomllib.loads((ROOT / "horizon-mod.toml").read_text())
            for dep in manifest["jar"]:
                path = args.jar_store / (dep["sha512"] + ".jar")
                with path.open("rb") as f:
                    if hashlib.file_digest(f, "sha512").hexdigest() != dep["sha512"]:
                        p.error(f"unexpected digest: {dep['id']}")
                z = stack.enter_context(ZipFile(path))
                if dep["id"] == "create":
                    jar = z
                layers.append((z, "jar" if dep["id"] == "create" else dep["id"] + "_jar"))
        else:
            jar = stack.enter_context(ZipFile(args.jar))
            layers.append((jar, "jar"))
        package = stack.enter_context(ZipFile(args.package)) if args.package else None
        audit_bar_buckets(jar)
        result = audit(Resolver(jar, args.cache, package, layers), states)
    if args.json:
        args.json.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    print("IDs:", len(result), "| states:", sum(r["state_count"] for r in result),
          "| blockstate provenance:", dict(Counter(r["blockstate_from"] for r in result)))
    ok = {"resolved_asset_references"}
    for r in result:
        issues = set(r.get("resource_status", [])) - ok
        if issues:
            print(r["id"], ", ".join(sorted(issues)))
    print("Coverage is offline: no rendering, player pack, or schematic parity claim.")


if __name__ == "__main__":
    main()
