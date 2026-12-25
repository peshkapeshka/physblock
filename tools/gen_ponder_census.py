#!/usr/bin/env python3
"""Audit pinned Create/Ponder registrations without loading the Java code.

Usage: python3 tools/gen_ponder_census.py CREATE_SOURCES.jar CREATE_BINARY.jar [--check]
The build is not changed; outputs only the reproducible documentation manifest.
"""
import argparse
import collections
import hashlib
import json
import pathlib
import re
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / "docs/ponder-6.0.10-census.json"
COLOURS = ("white orange magenta light_blue yellow lime pink gray light_gray cyan "
           "purple blue brown green red black").split()
DYNAMIC = {
    "DYED_VALVE_HANDLES": [f"{c}_valve_handle" for c in COLOURS],
    "PACKAGE_POSTBOXES": [f"{c}_postbox" for c in COLOURS],
    "SEATS": [f"{c}_seat" for c in COLOURS],
    "TABLE_CLOTHS": [f"{c}_table_cloth" for c in COLOURS],
}
# These name the audited implementations in this branch, not all bindings
# using a given template. All currently playable timelines still have shared
# Horizon rendering/input limitations.
PLAYABLE = {
    "KineticsScenes::shaftAsRelay", "KineticsScenes::shaftsCanBeEncased",
    "KineticsScenes::clutch", "KineticsScenes::gearshift",
    "KineticsScenes::creativeMotor", "KineticsScenes::handCrank", "KineticsScenes::speedometer",
    "ChainDriveScenes::chainDriveAsRelay", "KineticsScenes::cogsSpeedUp",
    "KineticsScenes::cogAsRelay", "KineticsScenes::largeCogAsRelay", "KineticsScenes::gearbox", "DeployerScenes::redstone",
    "RedstoneScenes::poweredLatch", "RedstoneScenes::poweredToggleLatch", "RedstoneScenes::analogLever",
}
PRIMITIVES = {
    "separate_sections": ("showIndependentSection", "makeSectionIndependent", "moveSection", "rotateSection", "setSectionRotationCenter", "setSectionTransformCenter"),
    "block_entity_data": ("modifyBlockEntityNBT", "modifyBlockEntity", "setKineticSpeed", "modifyKineticSpeed", "modifyBlock", "toggleRedstonePower", "moveDeployer"),
    "entity_timeline": ("createEntity", "createItemEntity", "modifyEntity", "removeEntity", "modifyEntities", "animateTrainStation", "spawnParticles"),
    "controls_and_overlays": ("showControls", "showFilterSlotInput", "showOutline", "chaseBoundingBoxOutline", "showLine", "showBigLine", "attachKeyFrame", "colored"),
    "camera": ("rotateCameraY", "scaleSceneView", "configureBasePlate", "setSceneOffsetY", "setNextUp"),
}
SOURCE_SHA = "376de15ca5acf720106a075ca4eb2ef53e63e0e5d9ec93523a1abbdd0f9f0cb4"
BINARY_SHA = "192c7b0be13f523dcec9a7a2393bbc2614c3c9bd3edb1f7720a97bcd4f0b87a7"
SRC_BINDS = re.compile(r'\b(AllBlocks|AllItems|Blocks|Items)\.(\w+)(?:\.get\(DyeColor\.(\w+)\))?')
CALL = re.compile(r'\.addStoryBoard\(\s*(?:((?:AllBlocks|AllItems)\.\w+)\s*,\s*)?'
                  r'"([^"]+)"\s*,\s*(\w+::\w+)((?:\s*,\s*AllCreatePonderTags\.\w+)*)\s*\)')

def source(archive, filename):
    matches = [p for p in archive.namelist() if p.endswith("/" + filename)]
    if len(matches) != 1:
        raise ValueError(f"ambiguous source {filename}: {matches}")
    return archive.read(matches[0]).decode()

def without_comments(text):
    return re.sub(r'//[^\n]*|/\*.*?\*/', '', text, flags=re.S)

def component_ids(s, ids, track_materials):
    if "TrackMaterial.allBlocks()" in s:
        return track_materials
    out = []
    for namespace, var, dye in SRC_BINDS.findall(s):
        if namespace in ("Blocks", "Items"):
            out.append("minecraft:" + var.lower())
        elif var in DYNAMIC:
            out.extend("create:" + x for x in DYNAMIC[var] if not dye or x.startswith(dye.lower()+"_"))
        else:
            out.append("create:" + ids[namespace][var])
    return out

def registered_ids(java):
    constants = {}
    for v, found in re.findall(
        r'\b([A-Z][A-Z_0-9]*)\s*=\s*(?:REGISTRATE\s*\.\s*(?:block|item)|'
        r'ingredient|coloredSeat|track|nixieTube|slidingDoor|slidingTrapdoor|casing|valveHandle)'
        r'\s*\(\s*"([a-z0-9_]+)"', java
    ):
        constants[v] = found
    return constants

def method_primitives(archive, method):
    owner, name = method.split("::")
    text = source(archive, owner + ".java")
    # Blank Java literals before balancing braces. Helpers (shared scene methods)
    # are intentionally not recursively classified here: no runtime claim follows.
    text = re.sub(r'"(?:[^"\\]|\\.)*"', '""', text)
    text = without_comments(text)
    match = re.search(r'\b(?:public|private|protected)\s+static\s+void\s+'
                      + re.escape(name) + r'\s*\([^)]*\)\s*\{', text)
    if not match:
        raise ValueError(f"cannot locate storyboard body: {method}")
    depth = 1
    end = match.end()
    for i,c in enumerate(text[end:],end):
        depth += (c == "{") - (c == "}")
        if not depth:
            body = text[end:i]
            return {k: calls for k, values in PRIMITIVES.items()
                    if (calls := [value for value in values if re.search(r'\b'+value+r'\s*\(',body)])}
    raise ValueError(f"unclosed storyboard body: {method}")

def is_declared(namespace, id_):
    path = ROOT / "data" / namespace / "horizon"
    return any((path / t / (id_+".json")).is_file() for t in ["block", "item"])

def census(sources, binary):
    scenes = without_comments(source(sources, "AllCreatePonderScenes.java"))
    tags = without_comments(source(sources, "AllCreatePonderTags.java"))
    blocks = registered_ids(source(sources, "AllBlocks.java"))
    items = registered_ids(source(sources, "AllItems.java"))
    ids = {"AllBlocks": blocks, "AllItems": items}
    tag_ids = dict(re.findall(r'([A-Z_]+)\s*=\s*loc\("([a-z_]+)"\)', tags))
    track_sources = source(sources, "TrackMaterial.java")
    assert re.search(r'\bANDESITE\s*=\s*make\(Create\.asResource\("andesite"\)\)', track_sources)
    # Vanilla 6.0.10 has one locally registered TrackMaterial, plus an open API.
    # Do not guess third-party track names from extra mods.
    track_materials = ["create:track"]
    assets = set()
    for p in binary.namelist():
        match = re.fullmatch(r"assets/create/ponder/(.+)\.nbt", p)
        if match:
            assets.add(match[1])

    records = []
    for statement in scenes.split(";"):
        if ".addStoryBoard(" not in statement:
            continue
        calls = list(CALL.finditer(statement))
        if len(calls) != statement.count(".addStoryBoard("):
            raise ValueError("unparsed storyboard statement: " + statement)
        first = statement.split(".addStoryBoard(", 1)[0]
        subjects = component_ids(first, ids, track_materials) if ".forComponents(" in first else []
        for call in calls:
            subject, resource, method, taglist = call.groups()
            resolved = component_ids(subject, ids, track_materials) if subject else subjects
            if not resolved or resource not in assets:
                raise ValueError((statement, resolved, resource))
            records.append({
                "template": f"create:ponder/{resource}.nbt",
                "storyboard": method,
                "subjects": resolved,
                "tags": ["create:" + tag_ids[tag] for tag in re.findall(r'AllCreatePonderTags\.(\w+)',taglist)],
                "port_status": "playable_partial" if method in PLAYABLE else "unported",
                "direct_source_primitives": method_primitives(sources, method),
            })

    registered_subjects=collections.defaultdict(list)
    for i, r in enumerate(records):
        for sub in r["subjects"]:
            registered_subjects[sub].append(i)
    tagdefs = collections.OrderedDict()
    for match in re.finditer(r'helper.registerTag\((\w+)\)(.*?);', tags, re.S):
        ident, body = match.groups()
        icons = component_ids(body.split(".title", 1)[0], ids, track_materials)
        tagdefs["create:" + tag_ids[ident]] = {
            "in_index": ".addToIndex()" in body,
            "icon": icons[0] if icons else None,
            "members": [],
            "dynamic_memberships": [],
        }
    for statement in tags.split(";"):
        match = re.search(r'\b(?:HELPER|itemHelper|helper)\.addToTag\((\w+)\)', statement)
        if not match:
            continue
        target = tagdefs["create:" + tag_ids[match[1]]]
        body = statement[match.end():]
        target["members"] += component_ids(body, ids, track_materials)
        if ".add(computer)" in body:
            target["dynamic_memberships"].append("computercraft:computer_advanced (if ComputerCraft is loaded and block exists)")
        else:
            unknown = re.findall(r'\.add\(\s*(?!AllBlocks\.|AllItems\.|Blocks\.|Items\.)([^\s][^;\n]+)', body)
            if unknown:
                raise ValueError(f"unparsed Ponder tag: {unknown}")
    declared = {
        f"create:{p.stem}"
        for kind in ["block","item"]
        for p in (ROOT / "data" / "create" / "horizon" / kind).glob("*.json")
    }
    entries = {
        sub: {"declared_in_port": is_declared(*sub.split(":",1)), "story_indices": bound}
        for sub, bound in sorted(registered_subjects.items())
    }
    return {
        "create": "6.0.10-280",
        "sha256_create_source": hashlib.sha256(pathlib.Path(sources.filename).read_bytes()).hexdigest(),
        "sha256_create_binary": hashlib.sha256(pathlib.Path(binary.filename).read_bytes()).hexdigest(),
        "original_templates": len(assets),
        "original_registrations": len(records),
        "distinct_storyboards": len({r["storyboard"] for r in records}),
        "distinct_registered_templates": len({r["template"] for r in records}),
        "distinct_subjects": len(entries),
        "declared_subjects": sum(e["declared_in_port"] for e in entries.values()),
        "records": records,
        "subjects": entries,
        "tags": tagdefs,
        "declared_items_and_blocks_without_direct_story": sorted(declared - entries.keys()),
        "unreferenced_templates": sorted(assets - {r["template"].removeprefix("create:ponder/").removesuffix(".nbt") for r in records}),
        "limits": {
            "direct_source_primitives": "Known direct calls in the storyboard body. Shared helper bodies are not scanned recursively; absence is not proof of no requirement.",
            "declared_in_port": "A Horizon data declaration, not runtime-mechanism verification or even a placeable item.",
            "unported": "A registered original storyboard with no runnable Rust timeline here.",
            "playable_partial": "Source-based scene playback, not full Ponder presentation. Runtime game QA is tracked separately.",
            "extra_mods": "TrackMaterial.allBlocks() is open to add-ons; this census lists the base Create track.",
        },
    }

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=pathlib.Path)
    p.add_argument("binary", type=pathlib.Path)
    p.add_argument("--check", action="store_true")
    args=p.parse_args()
    for path, sha in [(args.sources, SOURCE_SHA), (args.binary, BINARY_SHA)]:
        if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
            raise SystemExit(f"not the pinned Create 6.0.10-280 input: {path.name}")
    with zipfile.ZipFile(args.sources) as s, zipfile.ZipFile(args.binary) as b:
        result=json.dumps(census(s,b),ensure_ascii=False,indent=2)+"\n"
    if args.check:
        if OUT.read_text() != result:
            raise SystemExit("stale Ponder census")
    else:
        OUT.write_text(result)

if __name__ == "__main__":
    main()
