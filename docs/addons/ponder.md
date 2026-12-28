# Сцены Ponder без кода

Мод читает у каждого загруженного мода файлы

```text
assets/<мод>/ponder/index.json          какие сцены у каких предметов, категории
assets/<мод>/ponder/scenes/<имя>.json   сами сцены
```

После правки ресурсов нажмите F3+T. Команда `/ponder check mymod` разбирает и проигрывает сцены мода (без имени — все), называет файл, шаг и причину ошибки:
неизвестный ключ — тоже ошибка. Открыть сцену сразу на нужном тике: `/ponder mymod:sifter 1 120`.

## Указатель

```json
{
  "scenes": {
    "sifter": ["sifter", "sifter_belt"],
    "create:shaft": ["my_shaft_trick"]
  },
  "tags": [
    { "id": "create:kinetic_appliances", "items": ["sifter"] },
    { "id": "machines", "icon": "sifter", "index": true, "items": ["sifter"] }
  ]
}
```

Имена без `:` — из вашего мода. Предмету Create сцены добавляются в конец, категории Create — предметы. Категории: 
`create:kinetic_relays`, `kinetic_sources`, `kinetic_appliances`, `fluids`, `logistics`, `redstone`, `decoration`, `creative`,
`movement_anchor`, `contraption_actor`, `contraption_assembly`, `windmill_sails`, `arm_targets`, `train_related`,
`display_sources`, `display_targets`, `threshold_switch_targets`, `high_logistics`. Новой категории нужны переводы
`mymod.ponder.tag.machines` и `mymod.ponder.tag.machines.description`.

## Сцена

```json
{
  "id": "sifter",
  "plate": [0, 0, 5],
  "size": [5, 5, 5],
  "blocks": [
    { "cells": [[2, 1, 2, 2, 1, 2]], "state": "create:creative_motor[facing=up]" },
    { "cells": [[2, 2, 2, 2, 2, 2]], "state": "mymod:sifter" }
  ],
  "steps": [
    { "do": "show", "cells": [[0, 0, 0, 4, 0, 4]], "side": "up" },
    { "do": "wait", "ticks": 10 },
    { "do": "show", "cells": [[2, 1, 2, 2, 2, 2]], "side": "down" },
    { "do": "speed", "cells": [[2, 1, 2, 2, 2, 2]], "rpm": 32 },
    { "do": "text", "text": "text_1", "at": [2.5, 2.5, 2.5], "ticks": 60, "near": true },
    { "do": "keyframe" },
    { "do": "wait", "ticks": 70 },
    { "do": "finish" }
  ]
}
```

| Ключ | Значение |
|---|---|
| `id` | часть ключей перевода: заголовок `mymod.ponder.sifter.header`, реплики `mymod.ponder.sifter.text_1` |
| `plate` | подложка: x, z и сторона. Шахматные клетки y = 0 кладутся сами |
| `size`, `blocks` | постройка прямо в файле; позже записанный блок ложится поверх |
| `template` | вместо них — схема `mymod:ponder/sifter.nbt` (структура Minecraft, её делает структурный блок или пушка схем Create); подложка тогда — часть схемы |
| `scale`, `y`, `shadow` | масштаб, сдвиг по высоте, тень (`true`) |
| `lang` | чужое пространство имён переводов, если нужно |

Ничего не видно, пока его не показал `show`. `cells` везде — список коробок `[x0, y0, z0, x1, y1, z1]`, обе стороны включительно.
Стороны: `up`, `down`, `north`, `south`, `west`, `east`. Время идёт только в `wait`. Блоки сами ничего не делают: скорость,
состояния и предметы меняют шаги — как и в Ponder Create.

`link` — номер, который вы дали куску постройки или сущности через `"as": 1`.

### Постройка

| `do` | Ключи |
|---|---|
| `show` | `cells`, `side` — откуда приезжает; `as` — показать отдельным куском, `into` — добавить к куску, `ticks` (15) |
| `hide` | `cells` или `link`, `side` |
| `detach` | `cells`, `as` — сделать показанное отдельным куском |
| `move`, `turn` | `link`, `by` `[x, y, z]` (блоки или градусы), `ticks` (0 — сразу) |
| `pivot`, `steady` | `link`, `at` — центр поворота; `steady` держит кусок ровно |
| `set` | `cells`, `state`, `dust` — заменить блоки (с крошкой) |
| `change` | `cells` и правки состояния: `set` `{свойство: значение}`, `flip` `[свойства]`, `add` `{свойство: число}`, `cycle` `{свойство: [значения]}`, `state` + `keep` — другой блок с теми же свойствами |
| `restore` | `cells` — вернуть, как в начале |
| `power` | `cells` — переключить редстоун |
| `data` | `cells`, `set` — данные блок-сущности |
| `crack` | `at` — трещины |

### Движение машин

| `do` | Ключи |
|---|---|
| `speed` | `cells` и `rpm` либо `times` (во сколько раз; −1 — реверс) |
| `rotation` | `at`, `direction` — частицы скорости |
| `bearing`, `pulley`, `bogey`, `deployer` | `at`, `by`, `ticks` |
| `flap` | `at`, `out` — заслонка воронки или туннеля |
| `flow` | `at` — жидкость по трубам от этой клетки |
| `arm` | `at`, `phase` (`search_inputs`, `move_to_input`, `search_outputs`, `move_to_output`, `dancing`), `item`, `target` |
| `connect`, `board` | связать механические сборщики `a`, `b`; строка табло: `at`, `line`, `text`, `dye` |
| `stall` | `link`, `on` — предмет на ремне стоит |

### Flying structures and longer movements

These steps were added for the scenes of Create Simulated, Aeronautics and Offroad (`scenes/flying/`).
`ease` is a curve: `linear`, `cubic_smoothing`, `quintic_smoothing`, `quadratic_jump`, `quadratic_rise`, `quadratic_rise_out`,
`quadratic_rise_in_out`, `cubic_rise`, `elastic_out`, `soft_elastic_out`, `["asymptotic_acceleration", s]` or a list of three or more values.
`move` and `turn` take it as well. `run` is the number given with `as` to something that keeps running.

| `do` | Keys |
|---|---|
| `camera` | also `tilt`, in degrees |
| `zoom`, `lift` | `to`, `ticks`, `ease` (only `lift`): size and height of the whole scene |
| `shadow` | no `by`: switch the plate's shadow; with `by`, `ticks`, `ease`: move it |
| `signal` | `cells`, `power`: redstone strength |
| `speed` | `swivel: true`: the second shaft of a block (swivel bearing, torsion spring, analog transmission) |
| `value` | `at`, `key` (`Angle`, `TargetAngle`, `Needle`), `by`, `ticks` |
| `height` | `at`, `a`, `b`, `ticks`, `ease`, `radial`: altitude sensor |
| `propeller` | `as`, `at`, `link` (its sails), `side`, `rpm`, `sails` |
| `spin` | `run` and one of `air` (`{}` = none), `add` (another piece), `rpm`, `stop` |
| `air` | `as`, `at`, `side`, `ticks`, `amount`, `speed`, `radius`, `solid`, `link`: moving air alone |
| `borehead`, `borehead_stop` | `as`, `at`, `link`, `axis`, `rpm`; `run`, `at`, `now` |
| `end` | `run` |
| `tilt` | `link`, `at`, `ticks`, `direct`, `back`: the gyroscopic bearing leans against the piece |
| `rope`, `rope_to` | `as`, `a`, `b`, `length`, `sag`, `floor`; `link` and the values to change, `ticks`, `ease` |
| `flutter`, `perch` | a parrot flaps (`link`, `speed`, `ticks`) or sits on a piece (`link`, `on`, `at`, `ticks`) |
| `stretch`, `wind`, `airflow` | moving outlines: `slot`, `color`, `width`, `ticks`, `hold` and the corners |
| `crumble` | `lo`, `hi`, `state`: block crumbs |

More keys: `change` with `only` (just cells that hold this block), `box` with `link` and `lag` (goes along with a piece),
`text` with `bare` (no pointer line), `input` with `key` (a key binding), `hide` of a `link` with `ticks`.

### Предметы и сущности

`item` — id или `{"id": …, "count": …, "glint": true}`.

| `do` | Ключи |
|---|---|
| `put`, `take` | положить на ремень или депо: `at`, `side`, `item`, `as`; снять: `at` |
| `entity` | `type`, `at`, `motion`, `yaw`, `color`, `item`, `as` |
| `push`, `swap`, `remove` | по `link` (или `type`, `below`): `motion`; `item` |
| `parrot`, `pose`, `conductor`, `look` | попугай: `at`, `pose` (`poi`, `cursor`, `flap`, `dance`, `spin` + `on`), `wrench`, `as` |
| `cart` | вагонетка: `at`, `yaw`, `kind`, `as` |

### Подсказки

Цвет: `white`, `black`, `red`, `green`, `blue`, `slow`, `medium`, `fast`, `input`, `output` или `"ff8800"`.

| `do` | Ключи |
|---|---|
| `text` | `text` (ключ), `ticks`, `at` — куда указывает, `near`, `color`, `y` — для реплики без точки, `outline` |
| `input` | `at`, `side` (`up`, `down`, `left`, `right`), `ticks`, `mouse` (`left`, `right`, `scroll`), `item`, `hold` (`sneak`, `ctrl`), `icon` |
| `outline` | `cells`, `color`, `slot` — имя рамки, новая с тем же именем плавно её заменит, `ticks` |
| `box` | то же точной коробкой: `lo`, `hi` |
| `line` | `a`, `b`, `color`, `ticks`, `big` |
| `value_box` | `at`, `size`, `ticks` — рамка окошка значения |
| `glue`, `dust`, `particles` | частицы клея (`at`, `side`, `full`), редстоуна (`at`, `color`, `n`), любые (`at`, `kind` `{"type": "minecraft:block", "state": …}`, `motion`, `jitter`, `spread`, `n`, `ticks`) |

### Ход сцены

| `do` | Ключи |
|---|---|
| `wait` | `ticks` |
| `keyframe` | отметка на шкале; `late` — на 6 тиков позже |
| `camera` | `turn` — повернуть на градусы |
| `next_up` | `on` — показывать ли «Далее» |
| `finish` | сцена кончилась; дальше можно крутить её как есть |

Готовые образцы — 144 сцены Create в `assets/physblock/ponder/scenes/`: проще всего открыть похожую.
Предел сцены — 4096 блоков и 16 живых сущностей.
