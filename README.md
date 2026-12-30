<div align="center">

<img src="docs/images/title.png" alt="Physblock" width="580" />

<h3>Create 6.0.10 + физика твёрдых тел для Minecraft Horizon (Rust)</h3>

<p>
  <strong>Русский</strong> · <a href="README.en.md">English</a>
</p>

<p>
  <a href="https://discord.gg/YOUR_INVITE_HERE"><img src="https://img.shields.io/badge/Discord-Присоединиться-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" /></a>
  <a href="https://github.com/peshkapeshka/physblock/issues"><img src="https://img.shields.io/badge/Трекер%20ошибок-Сообщить%20о%20баге-ef4444?style=for-the-badge&logo=github&logoColor=white" alt="Трекер ошибок" /></a>
</p>

<p>
  <img src="https://img.shields.io/badge/Create-6.0.10-d49b35?style=for-the-badge" alt="Create 6.0.10" />
  <img src="https://img.shields.io/badge/Platform-Minecraft%20Horizon%20(Rust)-b86b27?style=for-the-badge" alt="Horizon" />
  <img src="https://img.shields.io/badge/Physics-Rapier%20Rigid%20Body-3b82f6?style=for-the-badge" alt="Rapier Physics" />
  <img src="https://img.shields.io/badge/License-GPL--3.0%20%2F%20MIT-22c55e?style=for-the-badge" alt="License" />
</p>

</div>

---

**Physblock** — порт мода **[Create](https://github.com/Creators-of-Create/Create) 6.0.10** на **[Horizon](https://github.com/horizon-rust/horizon)** (Minecraft, переписанный на Rust) с полноценной физикой блоков: любую постройку можно оторвать от мира, и она станет твёрдым телом с массой, инерцией, трением, плавучестью и аэродинамикой.

> [!NOTE]
> Неофициальный порт. Авторы Create, Create Aeronautics и Horizon к нему отношения не имеют — об ошибках порта пишите сюда, а не им.

---

## В движении

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_loop.gif" alt="Работающий паровой двигатель 9 уровня" width="100%" /><br />
      <sub><b>Паровой двигатель 9 уровня</b> — водяные колёса, шестерни, помпы и горелки всполохов в работе</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/kinetics_workshop_loop.gif" alt="Кинетическая мастерская в движении" width="100%" /><br />
      <sub><b>Кинетическая мастерская</b> — большое водяное колесо, миксер, пресс и дробильные колёса</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship.gif" alt="Полёт дирижабля на горячем воздухе" width="100%" /><br />
      <sub><b>Стимпанк-дирижабль в полёте</b> — горелка горячего воздуха, винты и физический полёт</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/biplane_flyby.gif" alt="Полёт физического биплана" width="100%" /><br />
      <sub><b>Физический биплан в полёте</b> — 5 двигателей, пропеллеры и аэродинамика в реальном времени</sub>
    </td>
  </tr>
</table>

---

## Что внутри

* **Механизмы Create** — вращение и нагрузка (SU), валы, шестерни, ремни, вентиляторы, прессы, миксеры, дробилки, механические крафтеры, паровые котлы и жидкости.
* **Логистика** — воронки, туннели, жёлоба, механические руки, посылки, складская сеть, лягушкопорты и фабричный контроллер.
* **Постройки (Contraptions)** — подшипники, поршни, шкивы, лифты, вагонетки. Блоки на них, в том числе чужих модов, работают на ходу.
* **Поезда** — рельсы, станции, расписания, светофоры, проезд через порталы Незера. Поезд сам держит чанки под собой и доезжает, даже если рядом никого нет.
* **Ponder** — **225** интерактивных обучающих сцен (169 из Create + 56 из авиации и физики): `/ponder` или удержание **W** на предмете.
* **Физика, авиация и транспорт** — блоки Create Simulated, Aeronautics и Offroad на решателе Rapier: физический сборщик, воздушные шары, пропеллеры, левитит, верёвки, лебёдки, колёса, поворотные подшипники, портативные двигатели, буровые подшипники, сенсоры и редстоун-модули.
* **Настройки** — фирменное окно настроек Create, из которого можно менять и конфиги других модов.
* **API для аддонов** — собственный кинетический блок крутится в одной сети с блоками Create после нескольких строк на Rust.

---

## Галерея

> Все скриншоты и GIF ниже сняты исключительно на **чистом Physblock** без каких-либо сторонних аддонов.

### Поезда и железные дороги

<p align="center">
  <img src="docs/images/train.png" alt="Поезд на виадуке перед порталом Незера" width="82%" /><br />
  <sub>Поезд на виадуке приближается к порталу Незера</sub>
</p>

### Паровая энергетика и кинетика

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_lv9.png" alt="Автономный паровой двигатель 9 уровня" width="100%" /><br />
      <sub>Автономный паровой двигатель 9 уровня с капельниковой фермой лавы</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/steam_engine_closeup.png" alt="Крупный план котла и шестерён" width="100%" /><br />
      <sub>Медный котёл, водяные колёса, шестерни, помпы и горелки всполохов</sub>
    </td>
  </tr>
</table>

### Физика, дирижабли и авиация

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship.png" alt="Стимпанк-дирижабль над океаном" width="100%" /><br />
      <sub>Стимпанк-дирижабль (19 758 блоков) над океаном</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/migz_airship_sunset.png" alt="Дирижабль на закате" width="100%" /><br />
      <sub>Силуэт дирижабля в лучах заката</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/images/biplane_flight.png" alt="Биплан с 5 двигателями в полёте" width="82%" /><br />
      <sub>5-моторный биплан с винтами, подшипниками рулей и сборкой в физическое тело</sub>
    </td>
  </tr>
</table>

### Заводы, мельницы и автоматизация

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/windmill.png" alt="Ветряная мельница на прибрежном холме" width="100%" /><br />
      <sub>Ветряная мельница на берегу залива</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/iron_factory.png" alt="Железный завод с дымящими трубами" width="100%" /><br />
      <sub>Полноценный железный завод с дымящими трубами и переработкой руды</sub>
    </td>
  </tr>
  <tr>
    <td align="center" colspan="2">
      <img src="docs/images/automation_workshop.png" alt="Мастерская автоматизации и логистики" width="82%" /><br />
      <sub>Маховик, механические крафтеры 3×3, пресс, миксер, механическая рука, активатор, дробильные колёса, хранилище, схемапушка, биржевой тикер и лягушкопорт</sub>
    </td>
  </tr>
</table>

### Ponder и настройки

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/ponder.png" alt="Интерактивная сцена Ponder" width="100%" /><br />
      <sub>225 встроенных интерактивных сцен Ponder</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/config.png" alt="Окно настроек Create" width="100%" /><br />
      <sub>Экран настроек Create и других модов инстанса</sub>
    </td>
  </tr>
</table>

---

## Установка

Нужны [лаунчер Horizon](https://github.com/horizon-rust/horizon) и версия игры `nightly-2026-12-27-32847fd` (Minecraft 26.4.1). На другой версии мод не соберётся: нативные моды привязаны к точной сборке.

**Из лаунчера.** Страница «Моды» → «Добавить из GitHub» → адрес этого репозитория.

**Из командной строки:**

```bash
horizon-launcher mods add-github https://github.com/peshkapeshka/physblock --instance ИМЯ_ИНСТАНСА
```

**Руками.** Скачайте `physblock.hmod` со страницы [Releases](../../releases), положите в папку `horizon-native-mods/` инстанса и включите мод в лаунчере.

При первом запуске лаунчер спросит о двух вещах:

1. **Разрешить нативный код.** Мод — программа на Rust, она выполняется с вашими правами. Исходники здесь, их можно прочитать.
2. **Скачать исходные файлы модов.** Модели, текстуры и звуки Create и его аддонов в этот мод не входят. Лаунчер берёт их у самих авторов: Create — с Modrinth, остальное — с их Maven.

Сборка идёт на вашем компьютере и занимает несколько минут, один раз для каждой версии мода.

**Рецепты.** Мод работает и без просмотрщика рецептов. Чтобы видеть рецепты машин Create, добавьте опциональный мод [JEI для Horizon](https://github.com/redere1234/jei-horizon) (`jei = 0.6.3`) — интеграция категорий Create включается автоматически.

**Сервер.** Мод нужен и на сервере, и у каждого игрока, одной версии.

---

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
| **Физический сборщик** | превратить постройку в физическое тело и обратно |

### Настройки

Кнопка с очками — в главном меню и в меню паузы. То же окно открывает команда `/catnip config`.

* **Client / Common / Server** — настройки Create с теми же названиями и значениями по умолчанию. Настройки сервера на чужом сервере меняет только оператор.
* **Access Configs of other Mods** — настройки остальных модов инстанса. Значения с пометкой *restart* подействуют после перезапуска игры.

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

---

## Чем отличается от Create

* Нет жезла симметрии и карты поездов; поддержаны порталы Незера, но не порталы других модов.
* Связанные текстуры, аддитивное свечение и часть теней недоступны модам Horizon или выглядят проще.
* Достижения Create выдаются, но критерии у них свои: движок не принимает чужие триггеры.
* Окно настроек не ставит одиночную игру на паузу. Несколько настроек видны, но ничего не меняют: в Horizon нет того, чем они управляют (`kineticValidationFrequency`, `fanBlockCheckRate`, `ejectorScanInterval`, `tickrateSyncTimer`, `explainRenderErrors`, `ignoreFabulousWarning`).

Нашли другое расхождение — напишите в [Issues](../../issues): как в Create, как здесь и как повторить.

---

## Свои дополнения

Аддон — обычный нативный мод Horizon, который зависит от `physblock` (сначала выполните первые две команды из раздела «Сборка из исходников» — они скачают SDK):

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

| Документация | Описание |
|---|---|
| [Быстрый старт](docs/addons/README.md) | первый блок и правила |
| [Вращение](docs/addons/kinetics.md) | валы, зубья, источники, нагрузка |
| [Блоки](docs/addons/blocks.md) | предметы, жидкости, рука, ключ, очки, окошки значений |
| [Постройки](docs/addons/contraptions.md) | сборка и рабочие блоки на ходу |
| [Ponder](docs/addons/ponder.md) | свои сцены без кода |

---

## Сборка из исходников

```bash
cargo install --locked --git https://github.com/horizon-rust/horizon --rev 32847fd831fbc510add5a2596e3350a8df2d0790 cargo-horizon-mod
cargo horizon-mod check          # скачивает SDK в .horizon/sdk и проверяет мод
cargo test --lib --features horizon-mod-api/testing
tools/addon.sh pack . physblock.hmod
```

В конце `check` пробует ещё и сборку под `wasm32`. Без `rustup target add wasm32-unknown-unknown` этот шаг закончится ошибкой; моду он не нужен, а SDK к тому времени уже скачан.

Исходники — в `src/`, данные — в `data/`. Большую часть данных пишут генераторы `tools/gen_*.py` по исходникам Create.

---

## Благодарности и лицензии

Эта ветка распространяется под лицензией [GNU GPL v3.0](LICENSE) и опирается на работу сообщества:

| Проект | Вклад | Лицензия |
|---|---|---|
| **[physblock](https://github.com/peshkapeshka/physblock)** (авторы physblock) | Основа мода: кинетика, машины, поезда и физика блоков | MIT ([LICENSE-physblock.txt](LICENSE-physblock.txt)) |
| **[Create](https://github.com/Creators-of-Create/Create)** и **[Ponder / Catnip](https://github.com/Creators-of-Create/Ponder)** | Оригинальный мод: механизмы, постройки, поезда, сцены | MIT (код) |
| **[Create Simulated, Aeronautics](https://github.com/Creators-of-Aeronautics/Simulated-Project)** и Offroad | Блоки и механики полёта и транспорта | MIT (код) |
| **[Just Enough Items](https://github.com/mezz/JustEnoughItems)** (mezz, порт Horizon: ckris Gamer / Hark) | Интеграция списка предметов и рецептов | MIT ([LICENSE-jei.txt](LICENSE-jei.txt)) |
| **[Sable](https://github.com/ryanhcode/sable)** (RyanHCode) | Часть физики твёрдых тел и аэродинамики | MIT с атрибуцией |
| **[Rapier](https://rapier.rs)** | Физический решатель | Apache-2.0 |

Схемы построек на скриншотах ([createmod.com](https://createmod.com)): *Airship by Migz* (Migz / Uberswe), *Windmill* и *Iron Factory* (Uberswe), *Self-Sufficient Level 9 Steam Engine* и *5-Engine Biplane* — использованы исключительно для демонстрации возможностей Physblock.

Подробный перечень перенесённого кода — в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

**Модели, текстуры, звуки и схемы Create и аддонов принадлежат их авторам (All Rights Reserved)** и сюда не входят.
Minecraft — товарный знак Mojang; проект не связан ни с Mojang, ни с Microsoft.
