"""Test the pure conversion and several representative emitted upstream recipes."""
import json
from pathlib import Path
import unittest

from gen_create_recipes import ROOT, convert, merge, recipe_unlocked, tag_resolves


from gen_materials import material_tag


class Recipes(unittest.TestCase):
    def test_regenerating_materials_preserves_coowned_ingredient_tag(self):
        alias = {'id': '#c:foods/doughs', 'required': False}
        existing = {'values': ['create:dough', alias, 'create:brass_sheet'],
                    'replace': False, 'remove': ['example:removed']}
        result = material_tag(existing, {'create:dough', 'create:brass_sheet'}, ['create:dough'])
        self.assertEqual(result, dict(existing, values=['create:dough', alias]))
        self.assertEqual(material_tag(result, {'create:dough'}, ['create:dough']), result)

    def recipe(self, name):
        return json.loads((ROOT/'data/create/recipe'/f'{name}.json').read_bytes())

    def test_exact_experience_wrapping_and_unpacking(self):
        compact = self.recipe('crafting/materials/experience_block')
        self.assertEqual(compact['key'], {'C': 'create:experience_nugget'})
        self.assertEqual(compact['pattern'], ['CCC'] * 3)
        self.assertEqual(compact['result'], {'id': 'create:experience_block', 'count': 1})
        unpack = self.recipe('crafting/materials/experience_nugget_from_block')
        self.assertEqual(unpack['ingredients'], ['create:experience_block'])
        self.assertEqual(unpack['result'], {'id': 'create:experience_nugget', 'count': 9})

    def test_preserves_native_cooking_and_smithing(self):
        roast = self.recipe('smelting/zinc_ingot_from_ore')
        self.assertEqual((roast['ingredient'], roast['cookingtime'], roast['experience']),
                         ('#c:ores/zinc', 200, 1.0))
        patch = self.recipe('crafting/appliances/netherite_backtank')
        self.assertEqual((patch['base'], patch['addition'], patch['template']),
                         ('create:copper_backtank', '#c:ingots/netherite',
                          'minecraft:netherite_upgrade_smithing_template'))

    def test_renamed_iron_chain_not_copper_chain(self):
        recipe = self.recipe('crafting/appliances/chain_from_zinc')
        self.assertEqual(recipe['result']['id'], 'minecraft:iron_chain')
        self.assertEqual(recipe['pattern'], ['S', 'C', 'S'])

    def test_keeps_exact_external_gate_and_uses_optional_tag_members(self):
        original = {'type': 'minecraft:crafting_shapeless', 'ingredients': [{'tag': 'c:metal'}],
                    'result': {'id': 'other:metal'},
                    'neoforge:conditions': [{'type': 'neoforge:mod_loaded', 'modid': 'other'}]}
        self.assertEqual(convert(original)['neoforge:conditions'], original['neoforge:conditions'])
        common = {'values': ['minecraft:zinc', {'id': '#third:metal', 'required': False}]}
        existing = {'values': ['example:metal']}
        spread = merge(common, existing)
        self.assertNotEqual(spread, existing)
        self.assertTrue(tag_resolves('c:metal', {'minecraft:zinc','example:metal'}, {'c:metal':spread}))
        self.assertFalse(tag_resolves('c:metal', {'example:metal'}, {'c:metal':spread}))

    def test_only_unlock_field_changes(self):
        document = {'criteria': {'has_the_recipe': {'trigger': 'minecraft:recipe_unlocked',
                                                    'conditions': {'recipe': 'create:x'}}}}
        self.assertEqual(recipe_unlocked(document)['criteria']['has_the_recipe']['conditions'],
                         {'recipes': 'create:x'})


if __name__ == '__main__':
    unittest.main()
