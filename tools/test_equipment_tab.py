import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from equipment_tab import equipment_group
import gen_diving


class EquipmentGenerators(unittest.TestCase):
    def test_preserves_foreign_items_and_deduplicates_own_slots(self):
        group = ['helm', 'boots']
        self.assertEqual(
            equipment_group(['before', 'boots', 'unrelated', 'helm', 'boots', 'next'], group, 'next'),
            ['before', 'helm', 'boots', 'unrelated', 'next'])
        self.assertEqual(equipment_group(['before', 'next'], group, 'next'),
                         ['before', 'helm', 'boots', 'next'])
        self.assertEqual(equipment_group(['before', 'next'], group, 'before', after=True),
                         ['before', 'helm', 'boots', 'next'])

    def test_two_generators_converge_without_moving_unrelated_tool(self):
        original=['press', 'tank', 'dive-boot', 'sword', 'helmet', 'armor-boot', 'paper']
        def generate(items):
            items=equipment_group(items, ['tank', 'dive-boot'], 'paper')
            return equipment_group(items, ['helmet','armor-boot'], 'dive-boot', after=True)
        self.assertEqual(generate(original),original)
        self.assertEqual(generate(generate(original)),original)

    def test_diving_check_never_writes_stale_or_missing_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            (root / 'a').write_text('untouched')
            with patch.object(gen_diving, 'P', root), patch.object(gen_diving, 'CHECK', True), patch.object(gen_diving, 'STALE', []) as stale:
                gen_diving.write('a', {'b':1})
                gen_diving.write('missing/file', {'c':2})
                self.assertEqual(stale,['a','missing/file'])
                self.assertEqual((root / 'a').read_text(),'untouched')
                self.assertFalse((root / 'missing').exists())


if __name__=='__main__':
    unittest.main()
