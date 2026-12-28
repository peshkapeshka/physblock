# physblock — Create for Minecraft Horizon

[Русский](README.md)

A port of **[Create](https://github.com/Creators-of-Create/Create) 6.0.10** to
[Horizon](https://github.com/horizon-rust/horizon), Minecraft rewritten in Rust, with block physics on top: a build can
leave the world and become a rigid body with mass, friction and buoyancy.

![Train](docs/images/train.png)

> An unofficial port. The authors of Create, Create Aeronautics and Horizon are not involved:
> report problems with the port here, not to them.

## What's inside

* **Create's machines**: rotation and stress, belts, fans, presses, mixers, crushers, crafters, steam, fluids.
* **Logistics**: funnels, tunnels, chutes, mechanical arms, packages, stock network, factory gauges.
* **Contraptions**: bearings, pistons, pulleys, elevators, minecarts. Blocks on them keep working, other mods' blocks too.
* **Trains**: tracks, stations, schedules, signals, portals. A train keeps its own chunks loaded.
* **Ponder**: 169 scenes, with `/ponder` or by holding W on an item.
* **Physics**: the physics assembler, ropes, winches, propellers and wheels of Create Aeronautics, Simulated and Offroad.
* **Config**: Create's config screen, which edits other mods' settings as well.
* **Addon API**: a few lines put your own block into Create's kinetic network.

## Install

You need the [Horizon launcher](https://github.com/horizon-rust/horizon) and the game version `nightly-2026-12-28-a397cae` (Minecraft 26.4.1). Native mods are tied to
one exact build.

* **Launcher**: Mods → Add from GitHub → this repository's address.
* **Command line**: `horizon-launcher mods add-github https://github.com/peshkapeshka/physblock --instance NAME`
* **By hand**: put `physblock.hmod` from [Releases](../../releases) into the instance's `horizon-native-mods/` folder and turn
  the mod on in the launcher.

On first start the launcher asks you to trust the native code (it runs with your rights) and to download the original mod files:
models, textures and sounds are not part of this mod and come straight from their authors. The mod is then compiled on your
computer, which takes a few minutes once per version.

For recipes, add `jei_horizon.hmod` from Releases to `horizon-mods/`. A server and all its players need the same version.

## Use

Everything works as in Create, so its guides apply. Start with `/ponder index`. The goggles button in the title and pause menus
opens the settings; so does `/catnip config`. `/physblock` commands control the physics.

## Addons

An addon is a native Horizon mod that depends on physblock. Start from the example,
`git clone -b gearworks https://github.com/peshkapeshka/physblock mymod`, and read
[docs/addons](docs/addons/README.md) (in Russian; the code samples speak for themselves).

## Credits and licences

physblock's code is licensed under the [GNU GPL v3.0](LICENSE). Earlier versions were released under MIT; that notice is kept in
[LICENSE-physblock.txt](LICENSE-physblock.txt). Some of the fixes come from the Create Rustified branch by skrdew (GPL-3.0).
The parts ported from other projects stay under their own licences. It ports code from Create, Ponder/Catnip, Create Simulated, Aeronautics and Offroad (MIT).
Some of the physics come from [Sable](https://github.com/ryanhcode/sable) (RyanHCode); they run on
[Rapier](https://rapier.rs) (Apache-2.0). Details are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

**The assets of Create and its addons belong to their authors (All Rights Reserved)** and are not included.
Not affiliated with Mojang or Microsoft.
