"""Backlog checks: source-only evidence never promotes unpublished rows."""
import copy
import json
import pathlib
import sys
import unittest

from gen_ponder_backlog import CENSUS, OUT, classify, lane

TRACE = None


class BacklogTests(unittest.TestCase):
    def test_camera_section_and_item_gaps_are_distinct(self):
        self.assertEqual(lane("configureBasePlate"), "camera")
        self.assertEqual(lane("world.hideSection"), "section_pose")
        self.assertEqual(lane("world.moveSection"), "section_pose")
        self.assertEqual(lane("world.createItemOnBelt"), "scene_item_track")
        self.assertEqual(lane("world.modifyBlockEntityNBT"), "machine_state")
        self.assertEqual(lane("effects.rotationSpeedIndicator"), "particles")
        self.assertEqual(lane("unrecognized"), "not_classified")

    def test_all_originals_remain_in_backlog_and_pairs_are_not_mixed(self):
        d = json.loads(OUT.read_text())
        self.assertEqual((d["original_methods"], d["method_template_pairs"]), (167, 169))
        self.assertEqual(d["source_clock_counts"], {"exact_source_clock": 127, "prefix_only": 40})
        self.assertEqual(d["runtime_counts"], {"c36_installed_slice": 8,
                                              "candidate_native_pending": 8, "not_playable": 151})
        self.assertEqual(sum(not t["fits_current_loader"] for r in d["rows"] for t in r["templates"]), 5)
        self.assertTrue(all((r["runtime"] == "not_playable" or r["storyboard"] == "KineticsScenes::speedometer")
                            and "authored_variants" in r["review_lanes"]
                            for r in d["rows"] if r["source"]["clock"] == "prefix_only"))
        large = next(r for r in d["rows"] if r["storyboard"] == "KineticsScenes::largeCogAsRelay")
        self.assertEqual(large["runtime"], "candidate_native_pending")
        self.assertIn("effects.rotationSpeedIndicator", large["review_lanes"]["particles"])

    def test_tampered_story_template_or_method_is_refused(self):
        if TRACE is None:
            self.skipTest("run with freshly extracted pinned JAR trace for negative test")
        original = json.loads(TRACE.read_text())
        c = json.loads(CENSUS.read_text())
        bad = copy.deepcopy(original)
        bad["scenes"].pop("ProcessingScenes::pressing")
        with self.assertRaisesRegex(ValueError, "differs"):
            classify(bad, c)
        bad = copy.deepcopy(original)
        bad["scenes"]["ProcessingScenes::pressing"]["templates"].pop("create:ponder/mechanical_press/pressing.nbt")
        with self.assertRaisesRegex(ValueError, "bindings differ"):
            classify(bad, c)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        TRACE = pathlib.Path(sys.argv.pop(1))
    unittest.main()
