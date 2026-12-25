"""Update one generator's consecutive equipment rows without reordering other mods' items."""

def equipment_group(items, group, anchor, *, after=False):
    # Keep the already integrated first position. Restore the known Create
    # order inside this group and remove duplicates. A fresh group still uses
    # its original integration anchor, without claiming adjacent items.
    owned = set(group)
    first = next((i for i, item in enumerate(items) if item in owned), None)
    remaining = [item for item in items if item not in owned]
    index = remaining.index(anchor) + int(after) if first is None else first
    return remaining[:index] + list(group) + remaining[index:]
