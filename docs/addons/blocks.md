# Предметы, рука, ключ, очки и остальное

Имя блока всюду полное: `"mymod:sifter"`. Замыкания получают `State` — состояние блока: `get`, `is`, `number`, `facing`,
`axis`, `with`.

## Хранилища

Чтобы блок грузили и разгружали машины Create, ничего из physblock не нужно — только контейнер Horizon:

```rust
let key = r.block_key("mymod:sifter");
r.block_container(&key, ModContainer {
    slots: 2,
    faces: std::array::from_fn(|_| vec![0, 1]),
    inputs: vec![0],
    outputs: vec![1],
    menu: None,
});
```

Обратное — положить или взять у соседа, чьим бы он ни был (сервер):

```rust
use physblock::api::storage;
let left = storage::insert(host, level, pos, Some(Direction::Up), stack);     // что не влезло
let fits = storage::room(host, level, pos, None, &stack);                     // только спросить
let got = storage::extract(host, level, pos, None, 16, |host, s| s.item().id(host).as_str() == "minecraft:coal");
```

Лежачий жидкостный бак — `api::fluids::lying_tank(r, "mymod:tank", LyingTank::default())`: трубы, ведро, ключ,
компаратор и паровой котёл работают как у `create:fluid_tank`. `heat` и `power` ослабляют котёл из такого бака.

Стоячее хранилище (как `create:item_vault`, но вверх) — `storage::silo(r, "mymod:silo")`. Состояния: `width`, `col`, `row`,
`part`, `large`; какие у них значения, написано у функции. Жёлоб со своей обшивкой и порцией —
`api::chutes::register(r, "mymod:chute", 64, "mymod:casing")`; свойства и формы блока возьмите из
`data/create/horizon/block/chute.json`.

Блок, который отдаёт чужое хранилище, а не своё: возможность `ITEMS` заводите сами, а `storage::window("mymod:port", |state| стороны)`
скажет упаковщику, чей это склад. `storage::beside` в `on_block_placed_by` подскажет, с какой стороны у нового блока есть хранилище.

Свою блок-сущность в её собственном тике читайте через `e.entity`, а не через `storage`: движок её в это время не отдаёт.

## Механическая рука — `api::arm`

```rust
arm::point("mymod:sifter", |_| Some(ArmPoint::top()));
arm::point("mymod:furnace", |s| (!s.is("closed")).then(|| ArmPoint::top().deposit_only().target([0.5, 0.8, 0.5])));
```

Если хранилища у блока нет, а рука должна отдавать ему предмет, как игрок кликом, — `arm::feed`. Последний параметр
`true` значит «только проверить». Ответ: `None` — не взял, `Some(остаток)` — взял, остаток рука понесёт дальше:

```rust
arm::feed("mymod:furnace", |host, level, pos, stack, simulate| fuel(host, level, pos, stack, simulate).then(|| stack.clone().shrink(1)));
```

## Пороговый переключатель — `api::threshold`

За хранилищами предметов и жидкостей переключатель следит сам. Блоку с другим показанием нужна запись; второй
аргумент — ключ перевода единицы измерения:

```rust
threshold::observable("mymod:boiler", "mymod.unit.bar", |host, level, pos| {
    Some(threshold::Reading { min: 0, value: pressure(host, level, pos)?, max: 100 })
});
```

## Гаечный ключ — `api::wrench`

`KineticBlock` включает ключ сам. Для остальных — `wrench::allow(id)`: крутит `axis`/`facing`, с Shift снимает в инвентарь.
Своё действие без Shift (`true` — сделано, поворачивать не надо):

```rust
wrench::on_use("mymod:valve", |host, click| {
    let next = click.state.with("open", if click.state.is("open") { "false" } else { "true" });
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS;
    host.block_state_id(&next).is_some_and(|s| click.level.set_block(host, click.pos, s, flags).is_ok())
});
```

## Очки — `api::goggles`

```rust
goggles::info("mymod:sifter", |host, target, tip| {
    let Some(data) = target.data(host) else { return };
    tip.title("Просеяно:");
    tip.value(count(&data).to_string(), goggles::GOLD);
});
```

Свои очки аддона: `goggles::wearable("mymod:monocle")` — надетый на голову предмет работает как инженерные очки.
Шлем с текстурой не из папки `entity/equipment`: `armor::helmet("mymod:monocle", "mymod:models/armor/monocle_layer_1")`.
Текстуру внесите в `assets/minecraft/atlases/blocks.json`, а предмету дайте `asset_id` в `minecraft:equippable`, иначе
над головой будет висеть его значок.

`goggles::worn(host)` на клиенте отвечает, надеты ли на игрока очки или их замена: для своей шкалы на экране.

`info` видно в очках, следом идут нагрузка и мощность. `hover` видно и без очков — для предупреждений. `target.data` — то,
что сервер прислал в `block_entity_update_tag`. Пустая подсказка не показывается.

## Окошко значения — `api::values`

Прокрутка и доска настроек Create для свойства состояния:

```rust
// число: свойство gear со значениями 1…8
values::Modes::number("gear", "mymod.gear", 1..=8).register("mymod:motor");
// режимы со значками из create:textures/gui/icons.png (столбец, строка)
values::Modes::icons("mode", "mymod.mode")
    .mode("push", "mymod.mode.push", [0, 5])
    .mode("pull", "mymod.mode.pull", [1, 5])
    .register("mymod:pusher");
```

`.towards_front(-5.0)` перед `register` сдвигает окошко на 5 пикселей от лица блока.

Подписи — ключи перевода вашего мода. Окошко видно на гранях, кроме концов вала и лица `facing`. Если блок рисуете вы, а
не `KineticBlock`, добавьте `values::render(&mut *e.draw, e.pos)` в `block_entity_submit`.

### Число с большим размахом

Число, которому тесно в состоянии блока, лежит в данных блок-сущности:

```rust
values::Amount {
    key: "Amount",                      // Tag::Int; клиенту — через block_entity_update_tag
    side_key: None,                     // Some(|state, face| "Other") — у граней свои числа
    title: "mymod.amount", row: "mymod.amount.row", format: "mymod.amount.format",   // «%s м³»
    above: None,                        // Some(ключ) — ещё ряд сверху, его значения с минусом
    min: 5, max: 500, step: 5,          // деление доски; отметка — через десять
    default: 500,                       // пока игрок ничего не выбрал
    clipboard: "Settings",              // имя настройки в буфере обмена
    slot: |_state, face, _aim| (face[1] == 0).then(|| (face, [0.5 + face[0] as f64 * 0.5, 0.5, 0.5 + face[2] as f64 * 0.5])),
}
.register("mymod:burner");
```

`slot` говорит, на какой грани окошко и где его середина. Пока игрок ничего не выбрал, ключа в данных нет — считайте
значение равным `default`. Рисует окошко тот же `values::render`.

`.register_shown("mymod:burner", |v| format!("{}x", v * v))` вместо `register` сам пишет подпись — для шкалы, где
показывают не хранимое число.

### Промежуток времени

`values::Interval` открывает доску «тики, секунды, минуты», как у латунных диодов Create. Окошко лежит на верхней
грани, надпись повёрнута по свойству `facing`:

```rust
values::Interval {
    key: "Delay", title: "mymod.gui.delay", min: 2, max: 72_000, default: 10, ticks: 59,
    zero: None, click: None, inverts: false, center: [0.5, 2.6 / 16.0, 0.5],
}
.register("mymod:timer");
```

Окошко на боковых гранях вместо верхней — `.register_at("mymod:timer", slot)`, где `slot` такой же, как у `Amount`.

`zero` — слово вместо нуля, `click` — короткий клик по окошку, `inverts` — копировать ли буфером свойство `inverted`.

## Окошко фильтра — `api::filters`

Клик кладёт в окошко образец предмета, предметы-фильтры Create забираются из руки и
возвращаются. Сервер, прицел, рамку и буфер обмена physblock берёт на себя.

```rust
use physblock::api::filters::{self, Place};

filters::Slot {
    // Окошки: грань, середина в клетке и поворот предмета в плоскости грани.
    places: |_state| vec![Place { face: [0, 1, 0], center: [0.5, 15.5 / 16.0, 0.5], turn: 0.0 }],
    accepts: |_host, _item| true,
}
.register("mymod:detector");
```

У разных граней свои фильтры — `filters::sided("mymod:bridge", |state, face| "ключ данных")`; читать их — `item_under`,
выбросить при поломке — `drop_under`.

* `filters::item(host, &nbt)` — что лежит в окошке, `filters::test(…)` — проходит ли предмет,
  `filters::fluid(host, &item)` — жидкость в предмете.
* В `block_entity_update_tag` отдайте клиенту `filters::saved(&nbt)`, в `block_entity_submit`
  позовите `filters::render(…)`, а при сломе блока — `filters::drop(…)`.

## Корпус на вал — `api::encasing`

`encasing::shaft("mymod:casing", "mymod:encased_shaft", None)` — клик предметом по валу Create ставит ваш блок с той же
осью; ключ с Shift возвращает вал. С `Some("mymod:casing")` предмет тратится и возвращается при снятии.

`encasing::block("mymod:cross", "create:brass_casing", "mymod:brass_cross")` — то же для вашего `KineticBlock` вместо вала.

## Нагрев — `api::heat`

```rust
heat::source("mymod:heater", |s| if s.is("lit") { Heat::Kindled } else { Heat::None });
```

Греет чашу и паровой котёл над собой: `Smouldering` — котлу пассивный нагрев, `Kindled` — рецепты `heated`, `Seething` —
`superheated`.

Пар: `heat::steam_consumer(id)` — блок на баке берёт пар наравне с двигателем, `heat::boiler_efficiency(host, level, бак)` —
какая доля полной мощности ему достаётся (0…1), `heat::boiler_base` — общий для всех клеток котла угол.

`heat::superheats(host, &stack)` — разогревает ли предмет горелку, как торт всполоха.

## Жидкости в мире — `api::fluids`

Жидкость с `world` в `data/<мод>/horizon/fluid/` нужно назвать physblock, тогда она льётся из труб, видна в баках,
туманит взгляд, превращает лаву в камень и крутит водяное колесо:

```rust
fluids::world("mymod:oil", Fluid::new("mymod:fluid/oil_still")
    .fog(0x201008, || 3.0)
    .rock("minecraft:tuff"));
```

`.flow(текстура)` — бока жидкости в обучающих сценах (обе текстуры впишите в `assets/minecraft/atlases/blocks.json`), `.backwards()` — колесо крутится в обратную сторону. Имя текущей жидкости `mymod:flowing_oil` подставляется само.
Плавать в ней Horizon не умеет: движение существ аддон считает сам.

`fluids::at(host, level, pos)` — какая жидкость в клетке, источник или поток.

## Шина — `api::wheels`

`wheels::tire("mymod:gear", 0.8, "mymod:block/gear")` в `register` — предмет надевается на крепление колеса Offroad:
радиус в блоках и модель, лежащая плашмя, как модель водяного колеса.

## Передатчик информации — `api::display`

```rust
display::source("mymod:sifter", "mymod.display.sifted", |host, level, pos| {
    let data = host.block_entity(level, pos)?.data(host)?;
    Some(count(&data).to_string())
});
```

Второй аргумент — ключ названия источника в окне передатчика. Строка обновляется раз в 100 тиков. `display::number`
делает то же для чисел: на табло они стоят на цифровых пластинках. Если показаний несколько, их выбирают в окне:

```rust
display::choice("mymod:gauge", "mymod.display.gauge", "GaugeSelection", &["mymod.display.heat", "mymod.display.mass"],
    |host, level, pos, chosen| read(host, level, pos, chosen));
```

`display::gauge` — то же, но один из вариантов рисует полоску заполнения. Его номер и доля 0…1 идут перед функцией
строки:

```rust
display::gauge("mymod:tank", "mymod.display.tank", "Mode", &["mymod.display.number", "mymod.display.bar"], 1,
    |host, level, pos| fill(host, level, pos), |host, level, pos, _| number(host, level, pos));
```

Блок может и принимать строки, как табло или табличка:

```rust
display::target("mymod:screen", 2, 20,
    |host, level, pos| (!ready(host, level, pos)).then_some("mymod.display.not_ready"),
    |host, level, pos, line, text| write(host, level, pos, line, text));
```

Числа — строк и знаков в строке. Первая функция говорит, почему писать сейчас нельзя (ключ перевода для окна
передатчика), вторая получает номер первой строки и сами строки.

`display::block_name(host, id)` — имя блока для строки табло; каждый игрок видит его на своём языке.

## Буфер обмена — `api::clipboard`

```rust
clipboard::settings("mymod:gauge", "Gauge", &["high", "low"]);
```

`clipboard::page(host, stack)` — строки страницы, открытой на планшете последней.

ПКМ буфером копирует эти ключи из данных блок-сущности, ЛКМ вставляет их в блок с тем же именем настройки. Числа и режимы
`api::values` копируются без этого.

## Клик предметом

Если ваш блок забирает клик предметом на сервере, игра клиента всё равно успеет показать блок из руки. Для блоков с
`KineticBlock` на телах physblock передаёт такие клики вашим `use_item_on` и `use_without_item` как есть, от
имени настоящего игрока.

## Удержание — `api::hold`

Рычаг или штурвал, который держат правой кнопкой и тянут мышью. `Hold` живёт на клиенте: `start` — взялись, `turn` — мышь
повернулась (`true` — взгляд стоит на месте), `tick` и `stop` — удержание и конец, `hud` — шкала у прицела, `tip` — ключ
подсказки. Значение на сервер шлёте вы сами.

```rust
struct Valve;
impl hold::Hold for Valve {
    fn start(&self, _: &dyn ClientHost, pos: [i32; 3], item: &str) -> bool { item != "create:wrench" && open(pos) }
    fn turn(&self, _: &dyn ClientHost, yaw: f64, _: f64) -> bool { rotate(yaw); true }
}
hold::register("mymod:valve", Valve);
```

Если деталь торчит за клетку блока, ответьте в `grab`, на чью деталь смотрит игрок, а в `outline` дайте её рамку.
`hold::holds(pos)` — держит ли игрок этот блок.

Методы с готовым ответом: `scroll` — колесо мыши (`true` — слот в руке не менять), `catches` — можно ли
схватиться с уже нажатой кнопкой.

## Приёмник редстоун-связи — `api::links`

```rust
let kind = r.block_entity_type("mymod:radar").blocks(&["mymod:radar"]).build();
links::receiver(r, "mymod:radar", &kind, |h| {
    h.sources.iter().filter(|s| s.offset[1] > 0.0).map(|s| s.power).max().unwrap_or(0)
});
```

Частоты, окошки, буфер обмена и сигнал — как у редстоун-связи Create; силу считает аддон. `offset` — где передатчик
относительно приёмника, в осях его клетки, и на постройке тоже. Передатчики приходят на любом расстоянии, предел из
настроек — `links::range()`. Блоку нужны свойства `facing` и `powered`. Ключи своих данных, нужные клиенту,
называют в `links::sync(&["Range"])`: свой `block_entity_update_tag` у приёмника не сработает.

## Передатчик редстоун-связи — `api::links::transmitter`

```rust
let kind = r.block_entity_type("mymod:button").blocks(&["mymod:button"]).build();
links::transmitter(r, &["mymod:button"], &kind,
    |state| (!state.is("locked")).then_some([first, second]),
    |now| Some(if now.state.is("powered") { 15 } else { 0 }));
```

`Window` — середина окошка в долях клетки и поворот предмета в нём. `None` вместо окошек — они закрыты, вместо
силы — прежняя сила. Состояние блока связь не меняет. Свои части этого вида подключайте после: клик по окошку — её.

`links::wildcard("mymod:any")` — такой предмет в окошке подходит к любой частоте.

## Аналоговый рычаг — `api::levers`

`levers::analog(r, "mymod:lever", &kind)` — сила 0…15, ручка, индикатор и очки, как у рычага Create; блоку нужен шаблон
`minecraft:lever`. `levers::settled(nbt)` — сила, которую рычаг уже отдаёт. Вместе с передатчиком — после него.

## Свойства для фильтра атрибутов — `filters::attribute`

```rust
filters::attribute("mymod:max_damage", filters::Attribute {
    values: |host, item| vec![host.max_damage(item.item()).unwrap_or(0).to_string()],   // строки для образца
    applies: |host, item, value| host.max_damage(item.item()).unwrap_or(0).to_string() == value,
});
```

Свойство встаёт в конец списка в окне фильтра. Подписи — `create.item_attributes.max_damage` и `….max_damage.inverted`,
значение подставляется вместо `%1$s`.

## Папки с чертежами — `schematics::folders`

`schematics::folders(5)` — стол видит чертежи в папках внутри `schematics` до пятого уровня, а перо сохраняет туда по
имени с `/`. Папка `uploaded` и ссылки не читаются.

## Блок аддона в чертеже — `schematics::Rules`

```rust
schematics::Rules::new()
    .keep("Instructions")                  // настройка под этим ключом данных
    .filter("PositiveFilter")              // окошко фильтра
    .cost(|s| vec![("mymod:board".into(), if s.is("up") { 2 } else { 1 })])
    .register("mymod:board");
```

Чертёж хранит только настройки. Частоты связи, материал копикета и `ScrollValue` хранятся сами, материал пушка берёт
со склада. Без `cost` блок стоит один свой предмет, а блок без предмета пушка пропускает.

## Дополнительные шаги секвенсора — `api::sequencer`

`sequencer::allow(Step::Sustain)` добавляет в окно секвенсорной передачи шаг «крутить до импульса», `Step::Time` — «крутить
время», `Step::Loop` — «сначала». Без аддона в списке только шаги Create. Подписи —
`create.gui.sequenced_gearshift.instruction.turn_await`, `turn_time`, `loop` и они же с `.descriptive`.

## Деталь на блоке и ключ — `wrench::detach`

`wrench::detach("mymod:button", |host, u| …)`: ключ снимает с блока деталь, а с Shift потом забирает и сам блок.

## Клик предметом — `api::clicks`

Если ваш `use_item_on` забирает клик, а в руке может быть блок, клиент успеет предсказать его установку, и блок
мигнёт. Предупредите клиента в `register`:

```rust
clicks::takes("mymod:hopper", |state, item| !state.is("full") && item == "minecraft:cake");
```

Ванильному предмету, которому вы добавили действие, нужен `clicks::item("minecraft:slime_ball")`: тогда клик им по
блоку постройки дойдёт до вашего `use_on`. Предметы аддона доходят и так.

По блокам игры на постройке кликает служебный игрок. Исключение — блоки, чьё окно открывается только самому игроку:
верстак, камнерез, точило, наковальня и другие станции, маяк, стол зачарования, кафедра с книгой. Остальным поможет
`clicks::by_player("minecraft:jukebox")`: он отдаёт клик самому игроку.

Предмету, которым блоки не ломают (`canAttackBlock` → `false`), нужен ещё `clicks::no_mining("mymod:gun", false)`: сами
щелчки вы забираете в `client_click_input`, а удержание левой кнопки по постройке physblock считает сам. `true` — и тогда,
когда предмет в другой руке.

## Копикет — `api::copycats`

Блок, который принимает вид положенного в него материала. Материал, его возврат, прочность, свет, звук и рисование общие
с копикетами Create; от вас — из каких брусков он собран. `Piece::new(куда, размер, откуда вырезать)`, всё в шестнадцатых:

```rust
use physblock::api::copycats::{self, Assist, Copycat, Piece};
copycats::register(r, "mymod:copycat", vec![(
    "mymod:copycat_half",
    Copycat::new(|_, put| {
        put(Piece::new([0.0, 0.0, 0.0], [16.0, 4.0, 16.0], [0.0, 0.0, 0.0]).skip(&[Direction::Up]));
        put(Piece::new([0.0, 4.0, 0.0], [16.0, 4.0, 16.0], [0.0, 12.0, 0.0]).skip(&[Direction::Down]));
    })
    .covered(|_, side| side != Direction::Up)       // где сплошной сосед закрывает грани
    .assist(|_| Assist::Around(Axis::Y)),           // клик таким же блоком ставит следующий рядом
)]);
```

`turned` и `flipped` поворачивают брусок вместе с вырезом. `grow` добавляет второй предмет в ту же клетку, как у плит, `shed` — снимает
ключом с Shift одну часть. Предмету, который ставит тот же блок в другом виде, нужен `copycats::item`. В описании блока поставьте
`occludes: false`, `requires_tool: true`, `dynamic_light: true`, а модель оставьте пустой.

## Снаряды картофельной пушки — `api::potato`

`potato::ammo("minecraft:potato")` отвечает, чем и как стреляет предмет (урон, перезарядка, число снарядов), или `None`.
`potato::launch(host, dimension, точка, скорость, &stack, 2.0)` стреляет без стрелка: точка — в мире, скорость — в
блоках за тик, последнее число — множитель урона. Предмет из хранилища забираете вы сами.
