<div align="center">

<img src="docs/images/title.png" alt="Physblock" width="580" />

<h3>Create 6.0.10 + Rigid-Body Block Physics for Minecraft Horizon (Rust)</h3>

<p>
  <a href="README.md">Русский</a> · <strong>English</strong>
</p>

<p>
  <a href="https://discord.gg/pVBKAXUeXu"><img src="https://img.shields.io/badge/Discord-Join%20Server-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Join Discord" /></a>
  <a href="https://github.com/peshkapeshka/physblock/issues"><img src="https://img.shields.io/badge/Issue%20Tracker-Report%20a%20Bug-ef4444?style=for-the-badge&logo=github&logoColor=white" alt="Issue Tracker" /></a>
</p>

<p>
  <img src="https://img.shields.io/badge/Create-6.0.10-d49b35?style=for-the-badge" alt="Create 6.0.10" />
  <img src="https://img.shields.io/badge/Platform-Minecraft%20Horizon%20(Rust)-b86b27?style=for-the-badge" alt="Horizon" />
  <img src="https://img.shields.io/badge/Physics-Rapier%20Rigid%20Body-3b82f6?style=for-the-badge" alt="Rapier Physics" />
  <img src="https://img.shields.io/badge/License-GPL--3.0-22c55e?style=for-the-badge" alt="GPL-3.0 License" />
</p>

</div>

---

**Physblock** is a native port of **[Create](https://github.com/Creators-of-Create/Create) 6.0.10** to **[Horizon](https://github.com/horizon-rust/horizon)** — Minecraft rewritten in Rust — with full rigid-body block physics built in: any structure can detach from the world and become a simulated rigid body with mass, inertia, friction, buoyancy, and aerodynamics.

> [!NOTE]
> Unofficial port. The authors of Create, Create Aeronautics, and Horizon are not involved — please report issues with this port here, not to them.

---

## In Motion

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_loop.gif" alt="Running Level 9 Steam Engine" width="100%" /><br />
      <sub><b>Level 9 Steam Engine</b> — waterwheels, meshing cogwheels, pumps, and blaze burners in live motion</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/kinetics_workshop_loop.gif" alt="Live Kinetics Workshop" width="100%" /><br />
      <sub><b>Kinetics Workshop</b> — large waterwheel, mixer, mechanical press, and spinning crushing wheels</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship.gif" alt="Hot-Air Steampunk Airship in Flight" width="100%" /><br />
      <sub><b>Steampunk Airship in Flight</b> — hot-air burner buoyancy, spinning propellers, and live rigid-body flight</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/biplane_flyby.gif" alt="Physics Biplane in Live Flight" width="100%" /><br />
      <sub><b>Physics Biplane in Flight</b> — 5 engines, propellers, and live aerodynamic flight</sub>
    </td>
  </tr>
</table>

---

## What's Inside

* **Create's Machines** — rotational kinetics and stress (SU), shafts, cogwheels, belts, fans, presses, mixers, crushing wheels, mechanical crafters, steam boilers, and fluids.
* **Logistics** — funnels, tunnels, chutes, mechanical arms, packages, stock networks, frogports, and factory gauges.
* **Contraptions** — bearings, pistons, pulleys, elevators, and minecarts. Blocks mounted on contraptions — including blocks from other mods — keep working in motion.
* **Trains** — tracks, stations, schedules, signals, and Nether portal travel. Trains keep their own chunks loaded and reach their destination even with no players nearby.
* **Ponder** — 169 interactive in-game tutorials via `/ponder` or holding **W** over an item.
* **Rigid-Body Physics** — physics assembler, ropes, winches, propellers, and wheels from Create Aeronautics, Simulated, and Offroad powered by Rapier.
* **Config Screen** — Create's configuration UI, which can also inspect and edit settings for other installed mods.
* **Addon API** — hook your own Rust block into Create's kinetic network, wrench, goggles, and contraptions in just a few lines.

---

## Showcase Gallery

> Every screenshot and animated GIF below was captured on **pure Physblock alone** — zero external addons installed.

### Trains & Railways

<p align="center">
  <img src="docs/images/train.png" alt="Train on viaduct approaching a Nether Portal" width="82%" /><br />
  <sub>Viaduct train approaching a Nether Portal</sub>
</p>

### Steam Power & Kinetics

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_lv9.png" alt="Self-sufficient Level 9 Steam Engine" width="100%" /><br />
      <sub>Self-sufficient Level 9 Steam Engine with dripstone lava farm</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_closeup.png" alt="Steam boiler and cogwheel close-up" width="100%" /><br />
      <sub>Copper boiler, waterwheels, meshing cogwheels, pumps, and blaze burners</sub>
    </td>
  </tr>
</table>

### Physics, Airships & Aviation

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship.png" alt="Steampunk Airship over the ocean" width="100%" /><br />
      <sub>Steampunk Airship (19,758 blocks) soaring above the ocean</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship_sunset.png" alt="Steampunk Airship at sunset" width="100%" /><br />
      <sub>Golden-hour silhouette over the waves</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/images/biplane_flight.png" alt="5-Engine Physics Biplane in flight" width="82%" /><br />
      <sub>5-engine biplane with propellers, bearing-driven control surfaces, and rigid-body physics assembly</sub>
    </td>
  </tr>
</table>

### Factories, Windmills & Automation

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/windmill.png" alt="Scenic Windmill on a coastal hill" width="100%" /><br />
      <sub>Coastal windmill overlooking an autumn bay</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/iron_factory.png" alt="Iron Factory with smoking chimneys" width="100%" /><br />
      <sub>Full-scale iron factory with smoking chimneys and ore processing lines</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/images/automation_workshop.png" alt="Automation and logistics workshop" width="82%" /><br />
      <sub>Brass flywheel, 3×3 mechanical crafters, press, mixer, mechanical arm, deployer, crushing wheels, item vault, schematicannon, stock ticker, and frogport</sub>
    </td>
  </tr>
</table>

### Ponder & Configuration

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/ponder.png" alt="Ponder interactive tutorial scene" width="100%" /><br />
      <sub>169 built-in interactive Ponder scenes</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/config.png" alt="Create configuration screen" width="100%" /><br />
      <sub>In-game config screen for Create and other instance mods</sub>
    </td>
  </tr>
</table>

---

## Benchmarks

Measured with **physblock only** (no addons, no shaders) vs. vanilla Horizon.

**Test System:** AMD Ryzen 5 5600 (6C/12T) · NVIDIA GeForce RTX 4060 Ti · 32 GB RAM · Windows 11 · 1280×720 · 12-chunk render distance (~637 loaded chunks) · VSync off, uncapped FPS · 20.0 TPS target (`50.0 ms` tick budget).

| Scenario | Avg FPS | Min / Max FPS | Server MSPT (Avg) | P50 / P95 / P99 | Resident RAM |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Vanilla Horizon (no mods)** | **1,434 FPS** | 1,341 / 1,544 | **7.3 ms** | 7.2 / 9.4 / 9.7 ms | **762 MB** |
| **physblock — Idle Overworld** | **924 FPS** | 836 / 967 | **13.1 ms** | 13.0 / 16.3 / 19.6 ms | **1,213 MB** |
| **physblock — 512 Spinning Kinetics** *(256 Cogwheels + 256 Shafts @ 256 RPM)* | **471 FPS** | 441 / 483 | **13.7 ms** | 13.6 / 15.1 / 16.4 ms | **1,229 MB** |
| **physblock — 512 Active Conveyor Belts** | **1,015 FPS** | 1,001 / 1,033 | **11.1 ms** | 11.1 / 12.3 / 15.2 ms | **1,229 MB** |
| **physblock — 64 Active Create Machines** *(16 Presses, 16 Mixers, 16 Fans, 16 Crushing Wheels)* | **809 FPS** | 798 / 823 | **11.1 ms** | 11.2 / 12.1 / 13.5 ms | **1,229 MB** |
| **physblock — 3 Dynamic 3D Physics Bodies (684 blocks, Rapier)** | **780 FPS** | 754 / 816 | **16.9 ms** | 16.8 / 20.4 / 22.8 ms | **1,255 MB** |

- Zero Java GC stutter (native Rust) — rock-solid **20 TPS** and **1.21–1.25 GB** resident RAM across all stress tests (684 live rigid-body physics blocks add only **+42 MB** RAM).

---

## Installation

You need the [Horizon launcher](https://github.com/horizon-rust/horizon) and game version `nightly-2027-01-01-0632bb9` (Minecraft 26.4.1). Native mods are tied to an exact game build and will not compile on other versions.

> [!IMPORTANT]
> **Preventing Horizon from leaving Physblock out after daily updates:** select **`nightly-2027-01-01-0632bb9`** on your instance and turn off automatic nightly updates (*Settings → Install new versions: Off*). If Horizon auto-updates to a newer nightly and reports *"physblock was left out of this build"* (which also disables addons that depend on Physblock), switch the instance back to the pinned nightly above or update Physblock to the newest release.

**From the launcher.** Open **Mods → Add from GitHub** and paste this repository's URL.

**From the command line:**

```bash
horizon-launcher mods add-github https://github.com/peshkapeshka/physblock --instance INSTANCE_NAME
```

**Manual install.** Download `physblock.hmod` from [Releases](../../releases), place it in your instance's `horizon-native-mods/` directory, and enable it in the launcher.

On first launch, the launcher prompts for two confirmations:

1. **Allow native code.** The mod is a Rust program executed with your user permissions. Full source code is right here for inspection.
2. **Download original mod assets.** Models, textures, and sounds from Create and its addons are not bundled in this repository. The launcher fetches them directly from their original authors (Create from Modrinth, others from their Maven repositories).

Compilation runs locally and takes a few minutes once per mod version.

**Recipes.** Physblock works without a recipe viewer. To view machine recipes in-game, drop `jei_horizon.hmod` from [Releases](../../releases) into `horizon-mods/` — it is [JEI para Horizon](https://github.com/redere1234/jei-horizon) with Create recipe categories (source on branch [jei_horizon](../../tree/jei_horizon)).

**Multiplayer.** Both the server and every connected player must install the exact same version of Physblock.

---

## Usage

Everything behaves like Create, so standard Create guides apply. The easiest place to start is `/ponder index`.

| Action | Effect |
|---|---|
| Hold **W** on an item in inventory | Open its interactive Ponder scene |
| Hold **Shift** / **Ctrl** on an item | Show summary / controls |
| Wear **Engineer's Goggles** | Inspect RPM, stress usage, and machine contents |
| **Right-click with Wrench** | Rotate block; **Shift + Right-click** to pick up |
| Hold **Right-click** on a value box | Open scroll value board |
| Hold **Alt** near a Toolbox | Open radial toolbox belt |
| **Physics Assembler** | Convert a structure into a rigid body and back |

### Settings

Click the goggles icon in the title or pause menu — or run `/catnip config`.

* **Client / Common / Server** — Create's configuration options with the same names and defaults. Server settings on remote servers can only be edited by operators.
* **Access Configs of other Mods** — inspect and edit configs for other mods in the instance. Options marked *restart* take effect after restarting the game.

Move the goggles HUD overlay with `/create overlay`, or reset its position with `/create overlay reset`.

### Physics Commands (Operator Required)

| Command | Effect |
|---|---|
| `/physblock assemble <from> <to>` | Assemble a region into a rigid body (up to 64³) |
| `/physblock settle [force]` | Snap physics bodies back into world blocks |
| `/physblock gravity <g>` | Set gravitational acceleration |
| `/physblock debris <true\|false>` | Toggle explosion debris physics |
| `/physblock purge` | Remove all active physics bodies and their blocks |
| `/physblock info`, `/physblock trains` | Inspect active physics bodies and trains |

---

## Differences from Create

* No Wand of Symmetry and no train map; Nether portals are supported, but third-party mod portals are not.
* Connected textures, additive glow, and some shadow effects are not exposed to Horizon mods or render in simplified form.
* Only a subset of blocks from Create Aeronautics, Simulated, and Offroad is currently ported.
* Create advancements are granted, though using custom criteria because the engine does not accept external triggers.
* Opening the config screen does not pause singleplayer. A few visible settings have no effect because Horizon has no equivalent subsystem (`kineticValidationFrequency`, `fanBlockCheckRate`, `ejectorScanInterval`, `tickrateSyncTimer`, `explainRenderErrors`, `ignoreFabulousWarning`).

Found another discrepancy? Open an [Issue](../../issues) describing how it works in Create, what happens here, and how to reproduce it.

---

## Building Addons

An addon is a standard Horizon native mod that depends on `physblock` (run the first two commands from *Building from Source* first to fetch the SDK):

```toml
# horizon-mod.toml
[dependencies]
physblock = "^0.1"
```

```rust
use mod_api::{self, Hooks, Registrar, RegistrationContext};
use physblock::api::prelude::*;

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        KineticBlock::new("mymod:grinder")
            .bottom_shaft()        // shaft on bottom face
            .stress_impact(4.0)    // SU load
            .register(r);
    }
}
```

With just that registration, the block spins from Create shafts, contributes to network stress, responds to the Wrench, displays in Engineer's Goggles, and keeps working on moving contraptions.

1. Start from the example on branch [gearworks](../../tree/gearworks) — includes a motor, machine, contraption actor, and Ponder scene:
   `git clone -b gearworks https://github.com/peshkapeshka/physblock mymod`
2. Check your addon: `tools/addon.sh check path/to/addon`
3. Package it: `tools/addon.sh pack path/to/addon mymod.hmod`

| Documentation *(Russian, with self-explanatory Rust examples)* | Topic |
|---|---|
| [Quick Start](docs/addons/README.md) | First block & fundamentals |
| [Kinetics](docs/addons/kinetics.md) | Shafts, cogs, generators, stress |
| [Blocks](docs/addons/blocks.md) | Items, fluids, interaction, wrench, goggles, value boxes |
| [Contraptions](docs/addons/contraptions.md) | Assembly & moving actors |
| [Ponder](docs/addons/ponder.md) | Data-driven scenes without code |

---

## Building from Source

```bash
cargo install --locked --git https://github.com/horizon-rust/horizon --rev 0632bb989214233e82dcd837950a521c15d97d02 cargo-horizon-mod
cargo horizon-mod check          # downloads the SDK into .horizon/sdk and checks the mod
cargo test --lib --features horizon-mod-api/testing
tools/addon.sh pack . physblock.hmod
```

At the end of `check`, `cargo-horizon-mod` also attempts a `wasm32` build. Without `rustup target add wasm32-unknown-unknown` that final step exits with an error; the native mod does not need wasm32 and the SDK is already downloaded by that point.

Rust sources live in `src/` and data files in `data/`. Most data definitions are generated from Create's sources via `tools/gen_*.py`.

---

## Credits & Licenses

Physblock's code is licensed under [GNU GPL v3.0](LICENSE). Earlier versions were released under MIT; that notice is kept in [LICENSE-physblock.txt](LICENSE-physblock.txt). Parts ported from other projects remain under their own licenses:

* **[Create](https://github.com/Creators-of-Create/Create)** (simibubi & the Create team) and **[Ponder / Catnip](https://github.com/Creators-of-Create/Ponder)** — MIT.
* **[Create Simulated, Aeronautics](https://github.com/Creators-of-Aeronautics/Simulated-Project)** & Offroad — MIT.
* Parts of the physics system ported from **[Sable](https://github.com/ryanhcode/sable)** (RyanHCode).
* **[Rapier](https://rapier.rs)** — rigid-body physics solver, Apache-2.0.
* Some of the fixes come from the Create Rustified branch by skrdew (GPL-3.0).
* Showcase build schematics ([createmod.com](https://createmod.com)): *Airship by Migz* (Migz / Uberswe), *Windmill* & *Iron Factory* (Uberswe), *Self-Sufficient Level 9 Steam Engine*, and *5-Engine Biplane* — used solely for live showcase captures.

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for a full breakdown of ported components.

**Models, textures, sounds, and schematics of Create and its addons belong to their respective authors (All Rights Reserved)** and are not included in this repository.
Minecraft is a trademark of Mojang; this project is not affiliated with Mojang or Microsoft.
