"""Read-only checks against the owner's original Create 6.0.10-280 resource JAR.

Run: CREATE_ORIGINAL_JAR=/path/to/create-1.21.1-6.0.10-280.jar python -m unittest \
  discover -s tools -p test_rail_station_summary_original.py
"""
from pathlib import Path
import json
import os
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
CACHED = Path.home() / ".gradle/caches/modules-2/files-2.1/com.simibubi.create/create-1.21.1/6.0.10-280"
PREFIX = "create.display_source.station_summary"


class OriginalStationSummary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = os.environ.get("CREATE_ORIGINAL_JAR")
        if not path:
            path = next(CACHED.glob("*/create-1.21.1-6.0.10-280.jar"), None)
        if not path:
            raise unittest.SkipTest("Original Create 6.0.10-280 JAR not installed")
        cls.jar = ZipFile(path)

    @classmethod
    def tearDownClass(cls):
        cls.jar.close()

    def test_locales_supply_original_time_cycle_and_summary_ui_resources(self):
        for locale in ("en_us", "ru_ru"):
            with self.subTest(locale=locale):
                lang = json.loads(self.jar.read(f"assets/create/lang/{locale}.json"))
                for key in ("", ".filter", ".train_name_column", ".platform_column",
                            ".now", ".seconds", ".minutes"):
                    self.assertTrue(lang[PREFIX + key])
                values = lang["create.flap_display.cycles.arrival_time"].split(";")
                self.assertEqual(len(values), 6)
                self.assertEqual(values[1:3], [lang[PREFIX + ".minutes"], lang[PREFIX + ".now"]])
                self.assertEqual(values[3:], [lang[PREFIX + ".seconds"].replace("%1$s", str(n))
                                             for n in (15, 30, 45)])

    def test_same_original_display_board_advancement_data(self):
        file = "data/create/advancement/display_board_0.json"
        upstream = json.loads(self.jar.read(file))
        self.assertEqual(json.loads((ROOT / file).read_text()), upstream)
        self.assertEqual(upstream["criteria"]["0"]["trigger"], "create:display_board_0_builtin")
        self.assertEqual(upstream["parent"], "create:track_signal")
