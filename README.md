# physblock — Create для Minecraft Horizon

[English](README.en.md)

Порт мода **[Create](https://github.com/Creators-of-Create/Create) 6.0.10** на
[Horizon](https://github.com/horizon-rust/horizon) — Minecraft, переписанный на Rust. К нему добавлена
физика блоков: постройку можно оторвать от мира, и она станет твёрдым телом с массой, трением и плавучестью.

![Поезд](docs/images/train.png)

> Неофициальный порт. Авторы Create, Create Aeronautics и Horizon к нему отношения не имеют:
> об ошибках порта пишите сюда, а не им.

## Что внутри

* **Механизмы Create** — вращение и нагрузка, ремни, вентиляторы, прессы, миксеры, дробилки, крафтеры, пар, жидкости.
* **Логистика** — воронки, туннели, жёлоба, механические руки, посылки, складская сеть, фабричный контроллер.
* **Постройки** — подшипники, поршни, шкивы, лифты, вагонетки. Блоки на них, в том числе чужих модов, работают на ходу.
* **Поезда** — рельсы, станции, расписания, светофоры, проезд через порталы. Поезд сам держит чанки под собой и
  доезжает, даже если рядом никого нет.
* **Ponder** — 169 обучающих сцен: `/ponder` или удерживать W на предмете.
* **Физика** — физический сборщик, верёвки, лебёдки, винты и колёса из Create Aeronautics, Simulated и Offroad.
* **Настройки** — окно настроек Create, в котором можно менять и настройки других модов.
* **API для аддонов** — свой блок крутится в одной сети с блоками Create после нескольких строк кода.

| | |
|---|---|
| ![Ponder](docs/images/ponder.png) | ![Настройки](docs/images/config.png) |

## Установка

Нужны [лаунчер Horizon](https://github.com/horizon-rust/horizon) и версия игры
`nightly-2026-12-28-a397cae` (Minecraft 26.4.1). На другой версии мод не соберётся: нативные моды привязаны к точной сборке.

**Из лаунчера.** Страница «Моды» → «Добавить из GitHub» → адрес этого репозитория.

**Из командной строки:**

```bash
horizon-launcher mods add-github https://github.com/peshkapeshka/physblock --instance ИМЯ_ИНСТАНСА
```

**Руками.** Скачайте `physblock.hmod` со страницы [Releases](../../releases), положите в папку
`horizon-native-mods/` инстанса и включите мод в лаунчере.

При первом запуске лаунчер спросит о двух вещах:

1. **Разрешить нативный код.** Мод — программа на Rust, она выполняется с вашими правами. Исходники здесь, их можно прочитать.
2. **Скачать исходные файлы модов.** Модели, текстуры и звуки Create и его аддонов в этот мод не входят.
   Лаунчер берёт их у самих авторов: Create — с Modrinth, остальное — с их Maven.

Сборка идёт на вашем компьютере и занимает несколько минут, один раз для каждой версии мода.

**Рецепты.** Мод работает и без просмотрщика рецептов. Чтобы видеть рецепты машин, поставьте `jei_horizon.hmod` из
[Releases](../../releases) в папку `horizon-mods/`: это [JEI para Horizon](https://github.com/redere1234/jei-horizon)
с категориями Create (исходники — ветка [jei_horizon](../../tree/jei_horizon)).

**Сервер.** Мод нужен и на сервере, и у каждого игрока, одной версии.

## Как пользоваться

Всё устроено как в Create, поэтому подходят любые его руководства. Начать проще всего с `/ponder index`.

| Действие | Что делает |
|---|---|
| **W** на предмете в инвентаре | обучающая сцена Ponder |
| **Shift** / **Ctrl** на предмете | описание / управление |
| **Инженерные очки** на голове | скорость, нагрузка и содержимое машин |
| **ПКМ ключом** | повернуть блок; с **Shift** — снять |
| удерживать **ПКМ** на окошке значения | доска настройки |
| **Alt** у ящика инструментов | пояс ящиков |
| **физический сборщик** | превратить постройку в физическое тело и обратно |

### Настройки

Кнопка с очками — в главном меню и в меню паузы. То же окно открывает команда `/catnip config`.

* **Client / Common / Server** — настройки Create с теми же названиями и значениями по умолчанию.
  Настройки сервера на чужом сервере меняет только оператор.
* **Access Configs of other Mods** — настройки остальных модов инстанса. Значения с пометкой *restart* подействуют после
  перезапуска игры.

Подсказку очков переставляет `/create overlay`, возвращает на место — `/create overlay reset`.

### Команды физики (нужны права оператора)

| Команда | Что делает |
|---|---|
| `/physblock assemble <от> <до>` | собрать область в тело (до 64³) |
| `/physblock settle [force]` | вернуть тела в мир блоками |
| `/physblock gravity <g>` | ускорение свободного падения |
| `/physblock debris <true\|false>` | обломки от взрывов |
| `/physblock purge` | удалить все тела вместе с блоками |
| `/physblock info`, `/physblock trains` | состояние тел и поездов |

## Чем отличается от Create

* Нет жезла симметрии и карты поездов; поддержаны порталы Незера, но не порталы других модов.
* Связанные текстуры, аддитивное свечение и часть теней недоступны модам Horizon или выглядят проще.
* Из Create Aeronautics, Simulated и Offroad перенесена только часть блоков.
* Достижения Create выдаются, но критерии у них свои: движок не принимает чужие триггеры.
* Окно настроек не ставит одиночную игру на паузу. Несколько настроек видны, но ничего не меняют: в Horizon нет того,
  чем они управляют (`kineticValidationFrequency`, `fanBlockCheckRate`, `ejectorScanInterval`, `tickrateSyncTimer`,
  `explainRenderErrors`, `ignoreFabulousWarning`).

Нашли другое расхождение — напишите в [Issues](../../issues): как в Create, как здесь и как повторить.

## Свои дополнения

Аддон — обычный нативный мод Horizon, который зависит от physblock (сначала выполните первые две команды из раздела
«Сборка из исходников» — они скачают SDK):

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
            .bottom_shaft()        // вал снизу
            .stress_impact(4.0)    // нагрузка
            .register(r);
    }
}
```

Этот блок уже крутится от валов Create, перегружает сеть, понимает ключ, виден в очках и работает на постройках.

1. Возьмите пример из ветки [gearworks](../../tree/gearworks) — мотор, машина, рабочий блок и сцена Ponder:
   `git clone -b gearworks https://github.com/peshkapeshka/physblock mymod`
2. Проверьте код: `tools/addon.sh check путь/к/аддону`.
3. Соберите пакет: `tools/addon.sh pack путь/к/аддону mymod.hmod`.

| Документация | |
|---|---|
| [Быстрый старт](docs/addons/README.md) | первый блок и правила |
| [Вращение](docs/addons/kinetics.md) | валы, зубья, источники, нагрузка |
| [Блоки](docs/addons/blocks.md) | предметы, жидкости, рука, ключ, очки, окошки значений |
| [Постройки](docs/addons/contraptions.md) | сборка и рабочие блоки на ходу |
| [Ponder](docs/addons/ponder.md) | свои сцены без кода |

## Сборка из исходников

```bash
cargo install --locked --git https://github.com/horizon-rust/horizon --rev a397caeaceaf33013856fcc42e439022effa5edb cargo-horizon-mod
cargo horizon-mod check          # скачивает SDK в .horizon/sdk и проверяет мод
cargo test --lib --features horizon-mod-api/testing
tools/addon.sh pack . physblock.hmod
```

В конце `check` пробует ещё и сборку под wasm32. Без `rustup target add wasm32-unknown-unknown` этот шаг закончится ошибкой;
моду он не нужен, а SDK к тому времени уже скачан.

Исходники — в `src/`, данные — в `data/`. Большую часть данных пишут генераторы `tools/gen_*.py` по исходникам Create.

## Благодарности и лицензии

Код physblock — [GNU GPL v3.0](LICENSE). Версии, которые вышли раньше, были под MIT; то уведомление сохранено в
[LICENSE-physblock.txt](LICENSE-physblock.txt). Код опирается на чужую работу, и она остаётся под своими лицензиями:

* **[Create](https://github.com/Creators-of-Create/Create)** (simibubi и авторы Create) и
  **[Ponder/Catnip](https://github.com/Creators-of-Create/Ponder)** — код MIT.
* **[Create Simulated, Aeronautics](https://github.com/Creators-of-Aeronautics/Simulated-Project)** и Offroad — код MIT.
* Часть физики — из [Sable](https://github.com/ryanhcode/sable) (RyanHCode).
* **[Rapier](https://rapier.rs)** — физический решатель, Apache-2.0.
* Часть исправлений — из ветки Create Rustified (skrdew), GPL-3.0.

Что именно и куда перенесено — в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

**Модели, текстуры, звуки и схемы Create и аддонов принадлежат их авторам (All Rights Reserved)** и сюда не входят.
Minecraft — товарный знак Mojang; проект не связан ни с Mojang, ни с Microsoft.
