# Аддоны для physblock

Аддон — обычный нативный мод Horizon, который зависит от physblock и зовёт его функции из `physblock::api`.
Ваш блок после этого крутится в одной сети с блоками Create, грузится их воронками и руками, ездит на постройках,
понимает ключ, показывает строки в очках и имеет свои сцены Ponder.

| Страница | О чём |
|---|---|
| этот файл | первый блок за пять минут, что работает само |
| [kinetics.md](kinetics.md) | вращение: валы, зубья, источники, нагрузка, свои модели |
| [blocks.md](blocks.md) | предметы и жидкости, рука, ключ, очки, окошко значения, корпус на вал, нагрев и пар, передатчик, клики предметом, копикеты, снаряды, фильтр атрибутов, секвенсор, папки чертежей |
| [contraptions.md](contraptions.md) | сборка построек и рабочие блоки на ходу |
| [bodies.md](bodies.md) | физические тела: координаты, масса, толчки |
| [propellers.md](propellers.md) | поток воздуха за винтом, свои подшипники |
| [ponder.md](ponder.md) | сцены и категории Ponder без кода |
| [ветка `gearworks`](../../../../tree/gearworks) | готовый аддон из трёх блоков, всё описанное в деле |

## Быстрый старт

Проще всего взять готовый пример и переименовать:
`git clone -b gearworks https://github.com/peshkapeshka/physblock mymod`. С нуля нужны два файла.

`horizon-mod.toml`:

```toml
id = "mymod"
name = "My Mod"
version = "0.1.0"
description = ""
authors = []
api = "0.2"
side = "both"
capabilities = ["registries"]

[dependencies]
physblock = "^0.1"

[native]            # те же три строки, что в horizon-mod.toml самого physblock
game = "26.4.1"
horizon = "050b30414bdb49c022cc73e0bcdee6af25f6ea6a"
mixins = "e59da9094f0c2fdda6c627fe9eff22dec6a906f0"
```

`Cargo.toml` — physblock сюда **не** вписывается, его добавляет лаунчер:

```toml
[package]
name = "mod-mymod"
version = "0.1.0"
edition = "2024"

[dependencies]
horizon-mod-api = { path = ".horizon/sdk/api/crates/horizon-mod-api" }
```

### Блок

Сам блок объявляется данными, как у любого мода Horizon: `data/mymod/horizon/block/grinder.json`.

```json
{
  "template": "minecraft:stone",
  "properties": { "hardness": 1.5, "explosion_resistance": 6.0, "sounds": "minecraft:stone" }
}
```

К нему — `assets/mymod/blockstates/grinder.json`, модель, `assets/mymod/items/grinder.json`,
`data/mymod/loot_table/blocks/grinder.json` и перевод `block.mymod.grinder`. Все файлы есть в примере.

### Код

```rust
use mod_api::{self, Hooks, Registrar, RegistrationContext};
use physblock::api::prelude::*;

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        KineticBlock::new("mymod:grinder")
            .bottom_shaft()        // вал снизу
            .stress_impact(4.0)    // нагрузка за 1 об/мин
            .register(r);
    }
}
```

Готово: блок входит в сеть, перегружает её, рисует конец вала, показывает нагрузку в очках, крутится и
снимается ключом, работает на телах и постройках.

### Проверка и сборка

```bash
tools/addon.sh check путь/к/аддону
```

проверяет код против physblock за секунды, без лаунчера и игры. Пакет:

```bash
tools/addon.sh pack путь/к/аддону mymod.hmod
```

`mymod.hmod` кладётся в `horizon-native-mods/` инстанса рядом с `physblock.hmod`. Мод, положенный руками, ещё надо включить:
в лаунчере или строкой `mod.mymod:true` в `horizon-mods.txt` инстанса. Собирает его лаунчер при «Играть»
(и один раз спросит разрешение на новый код). Если у аддона есть крейты кроме `horizon-mod-api`, закрепите их:
`horizon-launcher native-lock путь/к/аддону`.

## Что работает без кода

* **Воронки, шлюзы, жёлоба, ремни, метатель, упаковщики** видят любое хранилище предметов Horizon:
  `r.block_container` или возможность `ITEMS`.
* **Трубы, насосы, шланговый шкив** видят возможность `FLUIDS`.
* **Рецепты** всех машин — обычные датапаки: `data/mymod/recipe/*.json` с типами `create:crushing`, `create:milling`,
  `create:pressing`, `create:mixing`, `create:splashing`, `create:filling`, `create:sequenced_assembly` и прочими, в формате Create.
* **Теги**: в пакет аддона нельзя положить файл из чужого пространства, в том числе `data/create/tags`. Для ключа, потока
  вентилятора и хрупких блоков есть функции: `wrench::allow`, `airflow::transparent`, `BlockRules::brittle`.
* **Постройки** возят любые блоки вместе с их данными.
* **Сцены Ponder** — только json, см. [ponder.md](ponder.md).

## Правила

* Всё регистрируется в `register`. Вызов позже подействует не везде: модели к тому времени уже загружены.
* Наружу обещано только `physblock::api`. `api::VERSION` растёт, когда меняется уже существующее.
* Клетка (`[i32; 3]`) бывает на скрытом участке: блок на постройке стоит там по-настоящему. Поэтому расстояние до
  игрока по клетке не считайте, а клетку передавайте в API как пришла — она подходит везде.
* Необязательная зависимость: `physblock = { version = "^0.1", optional = true }`, а вызовы — внутри
  `mod_api::if_installed!(host, physblock, { … })`.

## Чего в API нет

* Машин, которые обрабатывают предметы **на ремне под собой** (как пресс и дозатор). Своя машина берёт
  предметы из своего хранилища, а ремень подаёт их воронкой.
* Своих вкладок настройки у чужих блоков, своих видов поездных тележек и портов посылок.
* Вызовов из wasm-модов: `api` — это обычный Rust, нужен нативный мод.
