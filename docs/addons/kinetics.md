# Вращение — `api::kinetics`

`KineticBlock` описывает блок и регистрирует его. Скорость — в об/мин вокруг **положительного** конца оси
(восток, верх, юг); знак — направление. Предел сети — 256.

## Валы

| Метод | Валы | Ось | Пример из Create |
|---|---|---|---|
| (ничего) | насквозь | свойство `axis`, без него — ось `facing` | вал |
| `.front_shaft()` | в сторону `facing` | ось `facing` | мотор |
| `.back_shaft()` | против `facing` | ось `facing` | вентилятор |
| `.bottom_shaft()` | снизу | Y | жернова |
| `.cross_shaft()` | насквозь поперёк горизонтального `facing` | X или Z | пресс |
| `.no_shaft()` | нет, только зубья | `axis`, `facing` или Y | — |
| `.shape(\|state\| …)` | любые вдоль одной оси | ваша | — |

`Shape` собирают так: `Shape::through(Axis::X)`, `Shape::one(Direction::Up)`, `Shape::none(Axis::Y)`, а
`Shape::split(ось, k)` — вал из двух половин, как у муфты: дальняя от источника крутится в `k` раз быстрее ближней, с какой
бы стороны он ни стоял; 0 разъединяет их. `kinetics::preferred_axis(level, pos)` — ось соседних валов для установки.

`.ratio(сторона, k)` делает вал с этой стороны в `k` раз быстрее самого блока. Отрицательное `k` — реверс, 0 — вал
отключён. Удвоитель, который выключается сигналом:

```rust
KineticBlock::new("mymod:doubler").shape(|s| {
    let axis = s.axis().unwrap_or(Axis::X);
    let out = match axis { Axis::X => Direction::East, Axis::Y => Direction::Up, Axis::Z => Direction::South };
    Shape::through(axis).ratio(out, if s.is("powered") { 0.0 } else { 2.0 })
})
```

Редуктор — блок с валами по разным осям. `Shape::sides(ось, |сторона| k)` спрашивает про каждую из шести сторон,
во сколько раз её вал быстрее блока; 0 — вала нет. Редуктор, где все четыре боковых вала крутятся, если смотреть
вдоль осей, в одну сторону:

```rust
KineticBlock::new("mymod:gearbox").shape(|s| {
    let axis = s.axis().unwrap_or(Axis::Y);
    Shape::sides(axis, |d| if Axis::of(d) == axis { 0.0 } else { side_sign(d) })   // +1 для востока, верха и юга, иначе −1
})
```

`.cog(Cog::Small)` и `.cog(Cog::Large)` добавляют зубья вокруг оси: цепляются и друг за друга, и за шестерни Create.

`.outer_cog(|state| k)` — малая шестерня снаружи, которая крутится отдельно от вала: в `k` раз быстрее его, 0 —
расцеплены. Вести может и вал, и шестерня. Если от шестерни вал пришлось бы раскрутить выше предельной скорости, они
расцепляются. На ходу отношение меняет `kinetics::set_outer_ratio` (зовите каждый тик), скорость — `outer_speed` на
сервере и `client_outer_speed` на клиенте. Её деталь помечают `Part::along_axis("…").outer()`.

Блок с валом сзади ставят как подшипник Create — к соседнему валу, а без него лицом к игроку:
`kinetics::directional_placement(level, e)` в `state_for_placement`. Для блока с валом поперёк лица (свойства `facing` и
`axis_along_first`, как у руки) — `kinetics::directional_axis_placement`, а сам вал —
`.shape(|s| Shape::through(kinetics::cross_axis(s)))`.

## Нагрузка и источники

* `.stress_impact(su)` — сколько блок занимает за 1 об/мин.
* `.stress_capacity(su)` — сколько даёт источник за 1 об/мин.
* `.stress_by(|s| (нагрузка, мощность))` — то и другое по состоянию блока: аккумулятор, который то берёт, то отдаёт.
* `.generates(|state| rpm)` — блок сам крутит сеть; 0 — не крутит.
* `.minimum_speed(rpm)` — ниже неё игрок видит предупреждение. Остановить машину должны вы сами.

Скорость, которой нет в состоянии блока, задают на ходу (сервер, действует со следующего тика):

```rust
kinetics::set_generated_speed(&*host, e.pos, 48.0);
kinetics::set_stress_capacity(&*host, e.pos, 32.0);
kinetics::set_stress_impact(&*host, e.pos, 2.0);
```

`.hand_crank()` — рукоятка: ПКМ полсекунды крутит сеть со скоростью 32 вокруг `facing`, с Shift — обратно, со звуком и
голодом, как у Create.

Эти значения не сохраняются в мире: после загрузки задайте их снова, проще всего — каждый тик.

Два источника в одной сети: ведёт быстрейший, остальные добавляют мощность. Встречное вращение ломает
поставленный блок — как в Create.

## Чтение

| Где | Функция |
|---|---|
| сервер | `kinetics::speed(&*host, pos)`, `kinetics::network(&*host, pos)` (`stress`, `capacity`, `overstressed()`) |
| клиент | `kinetics::client_speed(pos)`, `kinetics::client_network(pos)` |

Скорость перегруженной сети — 0. `kinetics::network_blocks(&*host, pos)` — клетки всех блоков этой сети; перебор
долгий, зовите его, когда нагрузка или мощность изменились.

## Вид

Неподвижную часть рисует обычная модель блока. Концы валов physblock рисует сам (`.hide_shafts()` отключает),
подвижные детали перечисляются:

```rust
.part(Part::up("mymod:block/fan_blades").speed(2.0).when(|s| !s.is("covered")))
```

| Деталь | Как стоит модель |
|---|---|
| `Part::fixed` | как есть |
| `Part::along_axis` | сделана вдоль Y, ложится вдоль оси блока |
| `Part::up` | сделана лицом вверх, поворачивается к `facing` |
| `Part::south` | сделана лицом на юг, поворачивается к `facing` |

`.speed(k)` — быстрее блока в `k` раз, 0 — стоит. `.cog_phase()` ставит деталь так, чтобы зубья попадали между
зубьями соседей. Можно указывать модели Create: `create:block/cogwheel_shaftless`.

## Своя блок-сущность

`register` возвращает тип блок-сущности с именем блока. К нему подключается ваша часть — на одном типе их может быть
несколько, ответ `Unchanged` одной не мешает другой:

```rust
let kind = KineticBlock::new("mymod:sifter").bottom_shaft().register(r);
let _ = r.block_entity_part(&kind, Sifter);
```

Тип, который реализует и `BlockEntityPart`, и `BlockPart`, движок подключает к блоку сам; `r.block_part` для того же
блока больше не нужен, иначе игра остановится с «attached twice».

Если тип объявлен у вас: `KineticBlock::…define()`, затем `kinetics::attach(r, &kind)`. Рисуете всё сами —
`api::draw`: `load_model` в `register`, затем `model`, `model_up`, `model_south`, `spin`,
`tinted` — модель с цветом, `flat` — то же без затенения (лампочки, линзы).

`kinetics::cog_at(level, pos)` — есть ли у соседа зубья, большие или малые, и вокруг какой оси.

`kinetics::shaft_towards(level, pos, side)` — выходит ли у соседа вал на эту сторону: пригодится при установке блока.

## Второй вал

`.second_shaft(|state| Shape::one(…), ёмкость)` — ещё один вал того же блока со своей сетью: блок берёт вращение
первым валом и отдаёт вторым. Скорость второго задаёт `kinetics::set_second_speed`, на первый она не влияет.
Деталь, которая крутится со вторым валом, — `Part::south("mymod:block/shaft_end").second()`.

Второй вал может идти и по другой оси. С нулевой ёмкостью он просто проходит насквозь — так два вала скрещиваются в
одной клетке и не мешают друг другу:

```rust
KineticBlock::new("mymod:cross").shape(|_| Shape::through(Axis::X)).second_shaft(|_| Shape::through(Axis::Z), 0.0)
```

## Цепь

`.chain()` — блок сцепляется цепью, как цепной привод, со своими и с приводами Create. Ему нужны свойства `axis`,
`axis_along_first` и `part` (`none`, `start`, `middle`, `end`). Состояние для установки даёт
`kinetics::chain_placement(level, pos, state)`, а в `update_shape` верните `kinetics::chain_update(level, e)`. С `.cog(…)`
соседи, не связанные цепью, сцепляются зубьями.

## Следящий подшипник

`api::bearings::register_swivel(блок, пластина, тик)` — подшипник, который держит угол, а не крутится
с валом. physblock собирает постройку от наружной шестерни или ПКМ, ставит в неё блок-пластину,
держит её на шарнире и передаёт вал сквозь подшипник на пластину. Тик отвечает, как держать:

```rust
bearings::register_swivel("mymod:swivel", "mymod:swivel_plate", |t| {
    if t.state.is("powered") {
        Grip::Hold { turn: t.cog * 0.3, stiffness: 1600.0, damping: 40.0 }   // градусы за тик
    } else {
        Grip::Free { friction: 0.3 }
    }
});
```

Блоку нужны свойства `facing` и `assembled` и описание с `outer_cog(|_| 0.0)`: шестерня крутится
отдельно от вала. Собранный выпускает вал только назад, пластина — только вперёд. Разбирают его
`bearings::toggle` по клетке подшипника или пластины: блоки встают так, как стояли до сборки.
Сломана любая половина — постройка остаётся телом. Подшипник, который сам уехал на тело,
держит свою постройку и там.

Деталь, которая смотрит против `facing`, — `Part::south("mymod:block/shaft_end").back()`.
