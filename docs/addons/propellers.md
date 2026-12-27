# Винты и подшипники — `api::airflow`, `api::bearings`

## Поток воздуха — `api::airflow`

Поток за винтом толкает существ и виден частицами. Тягу он не создаёт: её даёт `Bodies::push`,
см. [bodies.md](bodies.md).

```rust
use physblock::api::airflow::{self, Flow, Layer, Look};

const BLADES: [Layer; 1] = [Layer { offset: 0.5, inner: 0.0, outer: 1.0 }];

let flow = Flow { pos, direction: [0.0, 1.0, 0.0], airflow: 6.4, layers: &BLADES };
airflow::push(host, bodies, &flow);                                   // сервер, каждый тик
airflow::show(host, &flow, Look { amount: 2.0, smoothing: 0.5, max: 8 },
    &mut || airflow::ring(&BLADES[0], flow.direction));               // клиент, каждый тик
```

* `pos` и `direction` — в сетке, где стоит блок: в мире или на участке тела. `airflow` — м/с, минус дует назад.
* `Layer` — кольцо лопастей: насколько оно впереди середины блока и его радиусы.
* Игроков двигает их клиент, поэтому без `show` поток действует на всех, кроме них.
* `airflow::lines(host, tip, "mymod.fan", тяга, поток)` добавляет в очки имя, тягу и скорость воздуха.

### Катализатор вентилятора

```rust
airflow::catalyst("mymod:hot_grate", airflow::Processing::Blasting);   // поток дальше него плавит
airflow::transparent("mymod:grate");                                   // просто пропускает поток
```

Действует на вентиляторы Create. Блок может быть твёрдым: воздух всё равно пройдёт.

## Подшипник — `api::bearings`

physblock собирает постройку перед блоком и держит её на шарнире, а скорость, наклон оси и остановку
каждый тик решаете вы. Блок со свойством `facing` надо описать ещё и как `KineticBlock` с валом сзади.

```rust
use physblock::api::bearings;

KineticBlock::new("mymod:rotor").back_shaft().register(r);
bearings::register("mymod:rotor", 2, |t| {      // меньше двух парусов — не соберётся
    t.turn = t.shaft * 0.3;                     // градусов за тик: 1 об/мин = 0,3
    t.release = t.stop;                         // игрок попросил разобрать
});
```

| Поле `Turning` | Что это |
|---|---|
| `dimension`, `pos`, `state` | где подшипник и его состояние |
| `shaft`, `angle` | скорость вала (об/мин) и угол постройки (градусы) вокруг положительного конца оси |
| `stop` | игрок попросил разобрать; остаётся `true`, пока постройка не встанет блоками |
| `turn` | ответ: поворот за этот тик, градусы |
| `tilt` | ответ: поворот оси относительно блока, кватернион `[x, y, z, w]` |
| `release` | ответ: довернуть до ближайших 90° и поставить блоками |

* `t.cells()` — блоки постройки (`offset`, `state`, `sail`). Обходит её всю: зовите раз после сборки.
* `bearings::toggle(host, pos, player)` собирает постройку, а собранную просит остановить: для клика пустой рукой.
* `bearings::idle_actors(block)` — свёрла, пилы, плуги и косилки на такой постройке не работают.
* `bearings::client_rotation(pos)` — собран ли подшипник и как повёрнута постройка, для своей отрисовки.
* Ось наклоняется вокруг точки в `bearings::PIVOT` блока от его середины вдоль `facing`.
* Постройка — отдельное физическое тело: она весит, задевает мир и отдаёт корпусу момент.
