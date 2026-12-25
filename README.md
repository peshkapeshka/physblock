<p align="center">
  <img src="icon.png" alt="JEI para Horizon" width="140">
</p>

<h1 align="center">JEI para Horizon</h1>

<p align="center">
  <b>Just Enough Items, ahora en Horizon. · Just Enough Items, now on Horizon.</b>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/versi%C3%B3n-0.4.8-3b82f6?style=for-the-badge" alt="0.4.8">
  <img src="https://img.shields.io/badge/Horizon-Nightly%202026--12--13-8b5cf6?style=for-the-badge" alt="Horizon Nightly 2026-12-13">
  <img src="https://img.shields.io/badge/Minecraft-26.3-22c55e?style=for-the-badge" alt="Minecraft 26.3">
  <img src="https://img.shields.io/badge/licencia-MIT-f59e0b?style=for-the-badge" alt="MIT">
</p>

<p align="center"><a href="#-español">🇪🇸 Español</a> · <a href="#-english">🇺🇸 English</a></p>

---

## 🇪🇸 Español

Port de **Just Enough Items** (JEI) a Horizon: la lista de todos los ítems junto al inventario, con buscador, recetas y usos.

### ✨ Funciones

| Tecla / acción | Qué hace |
|---|---|
| 🔎 Buscador | Filtra por nombre, `@mod`, `$tooltip`, `#etiqueta`, con autocompletado |
| **R** | Recetas del ítem |
| **U** | Usos del ítem |
| **A** | Añadir a marcadores (con vista previa de la receta) |
| ➡️ Transferir | Pasa los ingredientes de una receta a la mesa |
| ✋ Arrastrar | Arrastra ingredientes a los huecos |
| 🧪 Modo trampa | Clic izquierdo = stack, derecho = uno, central = stack |

Páginas de crafteo, hornos, cortapiedras, herrería, combustible, compostaje, yunque, información e **Item Tags**. 40+ idiomas.

### 📥 Instalar

1. Usa **Horizon Nightly 2026-12-13** (build `7ec3f5b`).
2. Descarga `jei_horizon-0.4.8.hmod` desde [Releases](https://github.com/redere1234/jei-horizon/releases).
3. Ponlo en tu carpeta de mods y abre el juego.

### 🛠️ Compilar

```sh
cargo horizon-mod build --wasm
```

### 📜 Cambios

**0.4.8**
- Para Horizon Nightly 2026-12-13 (`7ec3f5b`); antes era para la build `f1bb66f`.
- Quitadas las tablas de datos vanilla copiadas (mezclas de pociones y efectos del estofado sospechoso): el SDK no tiene API para leerlas del juego, así que ya no hay página de pociones (soporte de elaboración) ni subtipos del estofado sospechoso.
- El SDK ya no da portapapeles a los mods Wasm: Ctrl+V en el buscador no pega y «Copiar ID de receta» pone el ID en el chat para copiarlo desde ahí. 57/57 tests pasan.

**0.4.7**
- Para Horizon Nightly 2026-11-22 (`f1bb66f`); antes era para la build `11cd443`.
- Descripción del mod limpia (ya no empieza con «0.4.3:»).
- Tests al día: clic central en modo trampa y la página Item Tags. 58/58 pasan.

Historial anterior en los archivos `README_0.4.x.md`.

---

## 🇺🇸 English

A port of **Just Enough Items** (JEI) to Horizon: every item listed next to your inventory, with search, recipes and uses.

### ✨ Features

| Key / action | What it does |
|---|---|
| 🔎 Search | Filter by name, `@mod`, `$tooltip`, `#tag`, with autocomplete |
| **R** | Show recipes |
| **U** | Show uses |
| **A** | Bookmark (with recipe preview) |
| ➡️ Transfer | Moves a recipe's ingredients into the grid |
| ✋ Drag | Drag ingredients into slots |
| 🧪 Cheat mode | Left click = stack, right = one, middle = stack |

Crafting, furnaces, stonecutter, smithing, fuel, composting, anvil, information and **Item Tags** pages. 40+ languages.

### 📥 Install

1. Run **Horizon Nightly 2026-12-13** (build `7ec3f5b`).
2. Download `jei_horizon-0.4.8.hmod` from [Releases](https://github.com/redere1234/jei-horizon/releases).
3. Drop it in your mods folder and launch.

### 🛠️ Build

```sh
cargo horizon-mod build --wasm
```

### 📜 Changelog

**0.4.8**
- Built for Horizon Nightly 2026-12-13 (`7ec3f5b`); previously for build `f1bb66f`.
- Removed the copied vanilla data tables (potion brewing mixes and suspicious stew effects): the SDK has no API to read them from the game, so there is no brewing page and no suspicious stew subtypes anymore.
- The SDK no longer gives Wasm mods a clipboard: Ctrl+V in the search box doesn't paste, and "Copy Recipe ID" puts the id in the chat box to copy from there. 57/57 tests pass.

**0.4.7**
- Built for Horizon Nightly 2026-11-22 (`f1bb66f`); previously for build `11cd443`.
- Clean mod description (no longer starts with "0.4.3:").
- Tests updated for middle-click cheat and the Item Tags page. 58/58 pass.

Earlier history in the `README_0.4.x.md` files.

---

<p align="center">
  Original JEI by <a href="https://github.com/mezz/JustEnoughItems">mezz</a> (MIT) · Horizon port by <b>ckris Gamer / Hark</b><br>
  <sub>Not affiliated with mezz or the JEI team.</sub>
</p>
