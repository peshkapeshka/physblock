# Физические тела — `api::bodies`

Блок на теле — настоящий блок, но стоит он на скрытом участке мира. `api::bodies` переводит его
координаты в видимые и даёт толкать тело.

```rust
use physblock::api::bodies;

bodies::on_tick(|_host, b| {
    for pos in engines(b.dimension) {
        let Some(body) = b.at_plot(pos) else { continue };       // блок стоит не на теле
        let Some(up) = b.direction(body, [0.0, 1.0, 0.0]) else { continue };
        let Some(at) = b.to_world(body, pos.map(|v| v as f64 + 0.5)) else { continue };
        b.push(body, up.map(|v| v * 20.0 / 20.0), at);           // сила 20 за один тик
    }
});
```

`on_tick` зовётся раз за серверный тик на каждое измерение; звать его в `register`.

На клиенте `bodies::seat(host)` — клетка, в которой сидит местный игрок (на постройке — клетка участка), а
`draw::camera(host)` — камера в координатах блока, который сейчас рисуют.

| Метод | Что даёт |
|---|---|
| `at(pos)`, `at_plot(pos)` | номер тела, на участке которого лежит клетка |
| `nearest(pos)` | номер такого тела и ближайшая к `pos` его клетка с блоком |
| `to_world`, `to_plot`, `direction` | точка и направление между участком и миром |
| `center_of_mass`, `mass` | центр масс в мире и масса в kpg |
| `velocity(body, точка)`, `angular_velocity` | скорость точки тела и вращение |
| `inverse_mass(body, точка, направление)`, `inverse_inertia(body, направление)` | насколько импульс 1 меняет скорость точки или вращения |
| `inverse(body)` | обратная масса и обратный тензор инерции в осях мира; нули у тела, которое сейчас ведут |
| `on_rails(body)` | едет ли тело по рельсам |
| `each_substep(f)` | звать `f` перед каждым подшагом физики этого тика, см. ниже |
| `push(body, импульс, точка)`, `twist(body, импульс)` | толкнуть в точке, закрутить |
| `gravity`, `air_pressure(y)` | сила тяжести и плотность воздуха на высоте |

Шаг физики внутри тика разбит на подшаги. Жёсткую силу, которая за тик успевает перемениться (пружина, демпфер), считайте
на каждом: посчитанная раз в тик, она раскачивает лёгкие тела.

```rust
bodies::on_tick(move |_host, b| {
    b.each_substep(move |s| {
        let Some(at) = s.to_world(body, point) else { return };
        let v = s.velocity(body, at);
        s.push(body, v.map(|v| -4.5 * v * s.seconds), at);       // s.seconds — длина подшага, не тика
    });
});
```

Заказ действует один тик. У `Substep` есть `to_world`, `direction`, `center_of_mass`, `velocity`, `angular_velocity`, `push`,
`twist` и `inverse`. Поезда ведёт путь: если `b.on_rails(body)`, толкайте его
раз в тик через `b.push`.

`rotation(body)` даёт поворот кватернионом. `draw_together(…)` за несколько тиков подводит одно тело к другому и держит
его жёстким суставом, `moor(…)` так же держит тело у места в мире: оба зовите каждый тик, пока нужна сцепка.
`merge(…)` делает блоки одного блоками другого. Клетки в них — участка, а `turn` — поворот ведомого тела в сетке главного.

Масса — в kpg Create Aeronautics; `push` и `twist` ждут **импульс**: силу, умноженную на время тика (1/20 с).

На клиенте `bodies::shown(точка)` говорит, где точка видна: точку участка переводит к телу, остальные не меняет.
`bodies::shown_body(клетка)` говорит, чья это клетка.
`bodies::shown_frame(точка, partial)` делает то же для кадра между тиками — для своей геометрии в мире.
`bodies::air_pressure(y, потолок)` считает давление без тела, в том числе на клиенте.

Мод, который не зависит от physblock и чьё имя не начинается с `physblock`, получает от `crosshair_target()` блок постройки
с его клеткой на участке, если постройка под прицелом ближе цели игры: так её видят подсказки вроде Jade.

Если блок помнит клетки других блоков (вторая половина, пара), слушайте `bodies::on_moved(|измерение, карта| …)`:
`карта` — `старая клетка → новая` для всего, что собралось в постройку или встало обратно в мир. Зовётся на сервере;
сами блоки участка появляются через несколько тиков.

## Луч — `api::rays`

`bodies.ray(host, от, до, жидкости)` находит первый блок на отрезке, будь он в мире или на постройке:

```rust
if let Some(hit) = bodies.ray(host, from, to, false) {
    // hit.block — клетка (у постройки — на её участке), hit.point — точка в мире, hit.body — постройка.
}
```

На клиенте то же делает `rays::seen(host, level, от, до, жидкости)`, по тому, что игрок видит сейчас. Существ луч не
замечает.

## Вес блока — `api::materials`

Вес physblock определяет по названию блока, неизвестный блок весит 1. Свой вес задают в `register`:

```rust
use physblock::api::materials::{self, Material};

materials::set("mymod:balloon", Material::weight(0.25));
materials::set("mymod:rubber", Material::weight(1.0).friction(1.65).restitution(0.5));
```

Парящий блок задаётся `Material::floating(Floating { .. })`: каждый держит до `lift_strength` кпг и вязко сопротивляется
движению. С `prevent_self_lift` подъём только уравновешивает вес и сам тело не поднимает. Ниже `transition_speed` (м/с)
действует сильное сопротивление (`slow_*`), выше остаётся слабое (`fast_*`).

```rust
materials::set("mymod:float_stone", Material::weight(1.0).floating(Floating {
    prevent_self_lift: true,
    lift_strength: 10.0,
    transition_speed: 3.0,
    slow_vertical_friction: 2.0,
    slow_horizontal_friction: 1.5,
    ..Floating::default()
}));
```

Есть ещё `volume` (плавучесть), `fragile` (ломается от удара) и `air_drag` (сила торможения о воздух при скорости 1 м/с).
