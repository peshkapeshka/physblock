# Create Rustified

A port of **[Create](https://github.com/Creators-of-Create/Create) 6.0.10** to
[Horizon](https://github.com/horizon-rust/horizon), Minecraft rewritten in Rust, with block physics on top: a build can
leave the world and become a rigid body with mass, friction and buoyancy.

> **Built on [physblock](https://github.com/peshkapeshka/physblock).** Create Rustified continues physblock 0.1.4 by the
> physblock contributors (MIT). Its kinetics, machines, trains and block physics are the ground this mod stands on. Thank you!

![Train](docs/images/train.png)

> An unofficial port. The authors of Create, Create Aeronautics and Horizon are not involved:
> report problems with the port here, not to them.

## What's inside

* **Create's machines**: rotation and stress, belts, fans, presses, mixers, crushers, crafters, steam, fluids.
* **Logistics**: funnels, tunnels, chutes, mechanical arms, packages, stock network, factory gauges.
* **Contraptions**: bearings, pistons, pulleys, elevators, minecarts. Blocks on them keep working, other mods' blocks too.
* **Trains**: tracks, stations, schedules, signals, portals. A train keeps its own chunks loaded.
* **Ponder**: 225 scenes (169 of Create, 56 of the flying mods), with `/ponder` or by holding W on an item.
* **Flying and driving**: blocks of Create Simulated, Aeronautics and Offroad: physics assembler, hot air balloons, propellers, levitite,
  ropes, winches, wheels, swivel bearings, portable engines, borehead bearings, sensors and redstone parts.
* **Config**: Create's config screen, which edits other mods' settings as well.
* **Addon API**: a few lines put your own block into Create's kinetic network.

## Install

You need the Horizon launcher and the game version `nightly-2026-12-27-32847fd` (Minecraft 26.4.1). Native mods are tied to
one exact build.

Put `create.hmod` into the instance's `horizon-native-mods/` folder and turn the mod on in the launcher.

On first start the launcher asks you to trust the native code (it runs with your rights) and to download the original mod files:
models, textures and sounds are not part of this mod and come straight from their authors. The mod is then compiled on your
computer, which takes a few minutes once per version.

A server and all its players need the same version.

## Use

Everything works as in Create, so its guides apply. Start with `/ponder index`. The goggles button in the title and pause menus
opens the settings; so does `/catnip config`. `/physblock` commands control the physics.

## Other mods inside

Falling Trees and the first parts of Create Crafts & Additions and Farmer's Delight are built in. Just Enough Items is built in too, with pages for Create and for these mods. Each has its own switch in the settings, under `addons`.

## Addons

An addon is a native Horizon mod that depends on this one; its internal id is still `physblock`. See
[docs/addons](docs/addons/README.md) (in Russian; the code samples speak for themselves).

## Credits and licences

| Project | What it gave this mod | Licence |
|---|---|---|
| **[physblock](https://github.com/peshkapeshka/physblock)** by the physblock contributors | The base of this mod, and most of its code | MIT |
| **[Create](https://github.com/Creators-of-Create/Create)** and Ponder/Catnip | The original mod: machines, contraptions, trains, scenes | MIT (code) |
| **Create Simulated, Aeronautics and Offroad** by The Simulated Team / The Creators of Aeronautics | Flying and driving: the original blocks and their behaviour | MIT (code) |
| **[Create Crafts & Additions](https://github.com/mrh0/createaddition)** by MRH | Electricity: wires, motor, alternator, rolling mill (still growing), with its pictures and models | MIT |
| **[Farmer's Delight](https://github.com/vectorwing/FarmersDelight)** by vectorwing | Farming and cooking: foods, crops, knives, cutting board, stove, cooking pot (still growing), with its pictures, models and sounds | MIT |
| **[Create Deco](https://github.com/talrey/CreateDeco)** by talrey | Decoration: coloured bricks and metal items (still growing), with its pictures | CC0 1.0 |
| **[Create: Design n' Decor](https://github.com/DrMango14/Create-Design-n-Decor)** by BBB | Decoration: nine more stones in all of Create's cuts, dark metal, stone metal, tiles (still growing) | Code MIT, art from the original file |
| **[Just Enough Items](https://github.com/mezz/JustEnoughItems)** by mezz, ported to Horizon by ckris Gamer / Hark | The item list and the recipe pages | MIT |
| **[Falling Trees](https://github.com/PhillXD/Falling-Trees)** by Phillip | Trees that fall when they are cut | MIT |
| **[Sable](https://github.com/ryanhcode/sable)** by RyanHCode | Parts of the block physics | MIT with attribution |
| **[Rapier](https://rapier.rs)** | The physics engine | Apache-2.0 |

Create Rustified is licensed under the [GNU GPL v3.0](LICENSE). The parts taken from the projects above stay under their own
licences, and their notices are kept: physblock's is in [LICENSE-physblock.txt](LICENSE-physblock.txt), the others are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The port is written with AI (Claude).

**The assets of Create and its addons belong to their authors (All Rights Reserved)** and are not included.
Not affiliated with Mojang or Microsoft.
