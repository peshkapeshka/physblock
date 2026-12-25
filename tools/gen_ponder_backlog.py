#!/usr/bin/env python3
"""Join the pinned source audit/census without promoting parsed scenes to playable."""
import argparse
import collections
import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
CENSUS = ROOT / "docs/ponder-6.0.10-census.json"
OUT = ROOT / "docs/ponder-6.0.10-backlog.json"

# Runtime/review evidence is explicit and never derived from the source parse.
BASE = {
    "KineticsScenes::shaftAsRelay", "KineticsScenes::shaftsCanBeEncased",
    "KineticsScenes::gearshift", "KineticsScenes::clutch",
    "KineticsScenes::creativeMotor", "KineticsScenes::handCrank",
    "KineticsScenes::cogAsRelay", "DeployerScenes::redstone",
}
CANDIDATE = {
    "ChainDriveScenes::chainDriveAsRelay": "Pinned source chain relay with real axis changes and rotating shafts. Native pending.",
    "KineticsScenes::cogsSpeedUp": "Original common-pivot two-rotor transformation and exact scene timings. Native pending.",
    "RedstoneScenes::poweredLatch": "Original state and circuit transitions; exact-NBT SDK passed. Native scene is pending.",
    "RedstoneScenes::poweredToggleLatch": "Original state and circuit transitions; exact-NBT SDK passed. Native scene is pending.",
    "RedstoneScenes::analogLever": "Exact 384-tick AST projection; isolated State chaser, original wire strengths and lamp. Native room test pending.",
    "KineticsScenes::speedometer": "Pinned gauge(true) helper, exact NBT and local dial, comparators and input widget. Generic source scanner still sees only a helper prefix; native rendering pending.",
    "KineticsScenes::gearbox": "Original vertical belt partials and a preserved original 16×32 sheet, authored gearbox port signs, source and SDK. Native visual/replay pending.",
    "KineticsScenes::largeCogAsRelay": "Exact template and source timing; isolated real rotor motion and a native particle provider are staged. Native pixels and seek/replay are pending.",
}
QUEUE = {
    "KineticsScenes::waterWheel": "blocked on original flowing water geometry, shared depth and wood surface variants",
    "FanScenes::direction": "blocked on original parrot FlappyPose + local airflow animation, not an ordinary GUI parrot",
    "KineticsScenes::cogsSpeedUp": "native review: both gauges and distinct 180° two-model rotation/lift",
    "KineticsScenes::largeCogAsRelay": "native review: ordinary remove/reveal, both live cogs and orbit indicators",
    "KineticsScenes::gearbox": "native review: original four-port rotations, same-depth vertical belt and direction indicators",
    "KineticsScenes::speedometer": "native QA: original dial, 32→128, item-only goggles and powered comparator",
    "RedstoneScenes::analogLever": "native QA: local State chaser over the exact wire sequence and lamp",
    "ChainDriveScenes::chainDriveAsRelay": "native review: original hide and exposed horizontal/vertical ports",
}
LANES = {
    "section_pose": ("Ponder renderer", "Same-depth translated/rotated section, its source cell ownership and lighting."),
    "scene_cells": ("Ponder scripts", "Scene-local state replacement, support callbacks and visual damage/power."),
    "machine_state": ("machine renderer", "Read-only authored visual data and tick/partial-tick behavior for the real machine."),
    "scene_item_track": ("Ponder renderer", "Real standalone item/entity or transported belt/depot stack, shared depth and transforms."),
    "scene_entities": ("Ponder renderer", "Original entity / special actor pose track with clock, lifecycle and stable scene transforms."),
    "overlays": ("Ponder GUI", "Original input/filter/key controls, Outliner, keyed/timed speech and leader."),
    "particles": ("Ponder renderer", "Original custom providers, appearance, motion and lifetime in scene coordinates."),
    "camera": ("Ponder GUI", "Original base bounds, scale, vertical offset and camera/next-story timing."),
    "authored_variants": ("Ponder scripts", "Resolve finite helpers, closures and parameters; do not guess post-prefix ticks."),
    "template_bounds": ("Ponder loader", "Bounded larger template loader and per-frame native scene budget."),
    "not_classified": ("Ponder scripts", "Read original action/arguments and assign the required renderer or isolated state."),
    "first_visual_fixture": ("Ponder + QA", "Validate the actual original per-cell visuals and scene; a clock is not a render."),
    "native_qa": ("native reviewer", "Open on pinned game, verify original on-screen effects, seek, Replay and exit."),
}
EXACT_CORE = {
    "title", "addKeyframe", "markAsFinished", "world.setKineticSpeed", "world.setBlock",
    "world.setBlocks",
}
SECTION = {
    "world.hideSection", "world.showIndependentSection", "world.hideIndependentSection",
    "world.showSectionAndMerge", "world.makeSectionIndependent", "world.moveSection",
    "world.rotateSection", "world.setSectionRotationCenter", "world.setSectionTransformCenter",
    "world.showIndependentSectionImmediately", "world.configureCenterOfRotation",
    "world.configureStabilization", "world.showSection", "showBasePlate",
}
CELLS = {
    "world.modifyBlock", "world.modifyBlocks", "world.toggleRedstonePower", "world.cycleBlockProperty",
    "world.restoreBlocks", "world.replaceBlocks", "world.destroyBlock", "world.incrementBlockBreakingProgress",
    "world.glueBlockOnto", "world.propagatePipeChange",
}
MACHINE = {
    "world.modifyBlockEntity", "world.modifyBlockEntityNBT", "world.modifyKineticSpeed",
    "world.multiplyKineticSpeed", "world.setFilterData", "world.flapFunnel", "world.toggleControls",
    "world.rotateBearing", "world.animateBogey", "world.animateTrainStation",
    "world.movePulley", "world.moveDeployer", "world.instructArm", "world.flashDisplayLink",
    "world.setDisplayBoardText", "world.dyeDisplayBoard", "world.changeSignalState",
    "world.connectCrafterInvs", "world.setCraftingResult", "world.conductorBlaze",
}
ITEM = {
    "world.createItemOnBelt", "world.createItemOnBeltLike", "world.createItemEntity",
    "world.removeItemsFromBelt", "world.stallBeltItem", "world.changeBeltItemTo",
}
ENTITY = {"world.createEntity", "world.modifyEntity", "world.modifyEntities"}
CAMERA = {"configureBasePlate", "setSceneOffsetY", "scaleSceneView", "rotateCameraY", "setNextUpEnabled", "removeShadow"}
HELPERS = {"world.getHolderLookupProvider", "addInstruction", "debug.enqueueCallback", "addLazyKeyframe"}


def lane(op):
    if op in EXACT_CORE:
        return None
    if op in SECTION:
        return "section_pose"
    if op in CELLS:
        return "scene_cells"
    if op in MACHINE:
        return "machine_state"
    if op in ITEM:
        return "scene_item_track"
    if op in ENTITY or op.startswith("special."):
        return "scene_entities"
    if op in CAMERA:
        return "camera"
    if op in HELPERS:
        return "authored_variants"
    if op.startswith("overlay."):
        return "overlays"
    if op.startswith("effects."):
        return "particles"
    return "not_classified"


def classify(trace, census):
    details = trace["scenes"]
    mapping = collections.defaultdict(lambda: collections.defaultdict(set))
    for reg in census["records"]:
        mapping[reg["storyboard"]][reg["template"]].update(reg["subjects"])
    if set(mapping) != set(details) or len(mapping) != census["distinct_storyboards"]:
        raise ValueError("source trace differs from the pinned census")
    rows = []
    for name, s in details.items():
        if set(mapping[name]) != set(s["templates"]):
            raise ValueError("template bindings differ for " + name)
        stages = "c36_installed_slice" if name in BASE else "candidate_native_pending" if name in CANDIDATE else "not_playable"
        review = []
        if name in BASE:
            review = ["Existing installed slice, prior native review at release level; not every frame/effect."]
        if name in CANDIDATE:
            review = [CANDIDATE[name]]
            if name in {"RedstoneScenes::poweredLatch", "RedstoneScenes::poweredToggleLatch", "KineticsScenes::largeCogAsRelay"}:
                review.append("Prior C39c scoped native review passed; latest combined candidate still awaits QA.")
            if name in {"KineticsScenes::speedometer", "RedstoneScenes::analogLever"}:
                review.append("Earlier C43 scoped native visual review passed; changes in a newer combined build still need scoped QA.")
            if name == "KineticsScenes::gearbox":
                review.append("C42b scoped native PASS: coherent moving cloth and casing, direction art, marker 156 and Esc; not exact Java gloss/sign timing.")
        needs = collections.defaultdict(list)
        operations = set(s["additional_direct_calls"])
        for calls in s["native_render_requirements"].values():
            operations.update(calls)
        for op in sorted(operations):
            group = lane(op)
            if group is not None:
                needs[group].append(op)
        if s["timeline_status"] != "exact_source_clock":
            needs["authored_variants"]  # also track a prefix that only stopped on an unknown delay/condition.
        if any(not t["nbt"]["fits_611d1b0_geometry_budget"] for t in s["templates"].values()):
            needs["template_bounds"]
        needs["native_qa"]
        if stages == "not_playable":
            needs["first_visual_fixture"]
        rows.append({
            "storyboard": name,
            "source": {"path": s["source"], "line": s["line"], "clock": s["timeline_status"],
                       "ticks": s["clock_ticks_extracted"], "events": s["scheduled_events"],
                       "stop_reason": s["stop_reason"]},
            "templates": [
                {
                    "resource": key, "subjects": sorted(mapping[name][key]), "sha256": t["sha256"],
                    "size": t["nbt"]["size"], "cells": t["nbt"]["cells"],
                    "fits_current_loader": t["nbt"]["fits_611d1b0_geometry_budget"],
                }
                for key, t in sorted(s["templates"].items())
            ],
            "runtime": stages, "queue": QUEUE.get(name), "evidence": review, "review_lanes": dict(needs),
        })
    return {
        "format": "physblock-ponder-backlog/v1",
        "runtime_basis": "C36 fe52986; candidates are not installed and no row claims original 1:1 pixels.",
        "source_sha256": census["sha256_create_source"], "binary_sha256": census["sha256_create_binary"],
        "original_methods": len(rows), "method_template_pairs": sum(len(r["templates"]) for r in rows),
        "runtime_counts": dict(collections.Counter(r["runtime"] for r in rows)),
        "source_clock_counts": dict(collections.Counter(r["source"]["clock"] for r in rows)),
        "review_lanes": {k: {"owner": owner, "needed": need} for k,(owner,need) in LANES.items()},
        "rows": rows,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source_trace", type=pathlib.Path)
    p.add_argument("--check", action="store_true")
    a = p.parse_args()
    result = classify(json.loads(a.source_trace.read_text()), json.loads(CENSUS.read_text()))
    data = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if a.check:
        if OUT.read_text() != data:
            raise SystemExit("Ponder backlog out of date")
    else:
        OUT.write_text(data)
    print(result["runtime_counts"], result["source_clock_counts"], result["method_template_pairs"])
