# Working on Create Rustified together

*Draft: the split below is a proposal until everyone has agreed to it.*

## Who does what

| Area | Who | Main files |
|---|---|---|
| Physics: flying, bearings, collisions, ropes, fluids | physblock's author (proposed) | `src/physics.rs`, `src/bearing.rs`, `src/shape.rs`, `src/walk.rs` |
| Moving and drawing contraptions | physblock's author (proposed) | `src/client.rs`, `src/mixins/` |
| Servers (later) | physblock's author (proposed) | |
| Schematics, menus, JEI | skrdmchi-dev | `src/schematic*`, `src/createui*`, `src/jei/` |
| Other mods inside this one | skrdmchi-dev | `src/addons/` |
| Bug reports, game tests, releases | skrdmchi-dev | |

You may work anywhere. In someone else's area, tell them first.

## Open tasks

Put your name in before you start, so nothing is built twice.

| Task | Area | Who | State |
|---|---|---|---|
| Does a station keep its flag on a contraption that carries its track? | Contraptions | free | not checked |
| Landing, long flights, balloons, ropes and docking compared with the original | Physics | free | not checked |
| Loconautics: drive and brakes | Other mods | free | open |
| Farmer's Delight: skillet, tomatoes, rice, pies, feasts | Other mods | free | open |
| Create Deco: the remaining blocks | Other mods | free | open |
| Playing on a server | Servers | free | open |

## How a change gets in

1. Clone [peshkapeshka/physblock](https://github.com/peshkapeshka/physblock) and start from its branch `create-rustified`. Its `main` stays as it is until both sides have tested the merged version.
2. Make a branch for one task: `git switch -c fix/station-flag`.
3. Keep it small and bring `main` into it often. `src/lib.rs`, `src/client.rs` and `src/physics.rs` are touched by almost everything, so put new code in files of its own where you can.
4. Open a pull request. Say what changed and what you saw in the game.
5. The other side looks at it and tries it, then it is merged. No force pushes to `main` or `create-rustified`.

## Rules

* **Exactly like the original.** Read the original mod's code first, where its licence allows it. Don't guess.
* **"Works" means seen in the game.** If it only compiles or only passes its tests, say so.
* **Never commit** the original mods' `assets/`, any `.jar` or any `.hmod`.
* **Check the licence** before taking anything from another mod, and add it to `THIRD_PARTY_NOTICES.md`.

## Building

The mod is built for one exact Horizon version, at the moment `nightly-2026-12-27-32847fd`. In the folder of the launcher:

```powershell
.\horizon-launcher.exe native-build "<folder of this repository>" --instance <your instance> --version nightly-2026-12-27-32847fd --allow-jar-downloads --trust-native-code
```

Use an instance made for testing, not the one with your own worlds.

## Licence

Create Rustified is GPL-3.0, and what you add here is released under it. You keep the copyright on your own work. physblock's MIT notice stays in `LICENSE-physblock.txt`. New code from here can't go back into an MIT project unless everyone who wrote it agrees.

## Still to agree on

- [ ] Is the split above right?
- [ ] Who decides when we disagree?
- [ ] Where do we talk (Discord, GitHub issues)?
