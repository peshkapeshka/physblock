"""Read-only Create 6.0.10-280 asset checks for the mounted controls and HUD."""
from pathlib import Path
from zipfile import ZipFile
import json
import os
import re
import struct
import unittest


class OriginalTrainVisuals(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cache = Path.home() / ".gradle/caches/modules-2/files-2.1/com.simibubi.create/create-1.21.1/6.0.10-280"
        path = os.environ.get("CREATE_ORIGINAL_JAR") or next(cache.glob("*/*280.jar"), None)
        if not path:
            raise unittest.SkipTest("Create 6.0.10-280 original JAR not available")
        cls.jar = ZipFile(path)

    @classmethod
    def tearDownClass(cls):
        cls.jar.close()

    def test_only_virtual_variant_bakes_the_handles_the_moving_renderer_draws(self):
        def model(name):
            return json.loads(self.jar.read(f"assets/create/models/block/controls/{name}.json"))

        def coordinates(element):
            return tuple(element["from"]), tuple(element["to"])

        base = coordinates(model("train/lever")["elements"][0])
        pair = tuple((x + 6, y, z) for x, y, z in base)
        for file, expected in (("block_open", 0), ("block_closed", 0), ("block_virtual", 2)):
            with self.subTest(file=file):
                found = [e for e in model(file)["elements"] if coordinates(e) in (base, pair)]
                self.assertEqual(len(found), expected)

        variants = json.loads(self.jar.read("assets/create/blockstates/controls.json"))["variants"]
        for facing in ("north", "east", "south", "west"):
            for wet in ("true", "false"):
                view = f"facing={facing},open=true,virtual=false,waterlogged={wet}"
                self.assertEqual(variants[view]["model"], "create:block/controls/block_open")

    def test_original_widgets_atlas_and_train_message_arguments_match(self):
        png = self.jar.read("assets/create/textures/gui/widgets.png")
        self.assertEqual(struct.unpack(">II", png[16:24]), (256, 256))
        for locale in ("en_us", "ru_ru"):
            with self.subTest(locale=locale):
                lang = json.loads(self.jar.read(f"assets/create/lang/{locale}.json"))
                keys = {
                    "create.train.arrived_at": {"1"},
                    "create.train.departing_from": {"1"},
                    "create.contraption.controls.approach_station": {"1", "2"},
                }
                for key, args in keys.items():
                    self.assertEqual(set(re.findall(r"%([1-9][0-9]*)\$s", lang[key])), args)
