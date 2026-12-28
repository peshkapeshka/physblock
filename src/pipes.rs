//! Create (MIT) — TransparentStraightPipeRenderer: still sprites also for material fluids.
//! Трубы Create (MIT): стеклянная (`GlassFluidPipeBlock`, `AxisPipeBlock`, `StraightPipeBlockEntity`,
//! `TransparentStraightPipeRenderer`), в корпусе (`EncasedPipeBlock`, `FluidPipeBlock.tryEncase`
//! через `EncasableBlock`), умная (`SmartFluidPipeBlock`, `SmartFluidPipeBlockEntity` с
//! `SmartPipeFilterSlot`), ключ по трубе (`FluidPipeBlock.onWrenched`), концы труб
//! (`PipeAttachmentModel`, `FluidTransportBehaviour.AttachmentTypes`), оси вентиля
//! (`FluidValveBlock.getPipeAxis`). Модели — из jar Create.

use super::*;
use crate::fluids::{ENCASED, GLASS, PIPE, SMART, VALVE};
use crate::kinetics::{block_of, prop};
use crate::transport::{horizontal_angle, rotate_centered_y, voxel};
use mod_api::{BlockEntityPart, BlockPart, Compound, InteractionResult, ItemStack, Tag};

/// Фильтр умной трубы в данных блок-сущности.
pub(crate) const FILTER: &str = "PbSmartPipeFilter";
/// Жидкость, что сейчас течёт через стеклянную трубу (для отрисовки).
const FLOW: &str = "PbFlow";
const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
const AXES: [&str; 3] = ["x", "y", "z"];

static REGULAR:std::sync::LazyLock<Mutex<HashMap<String,std::collections::BTreeSet<[i32;3]>>>>=
    std::sync::LazyLock::new(||Mutex::new(HashMap::new()));
pub(crate) fn queue_regular(dim:&str,pos:IVec3){
    REGULAR.lock().unwrap_or_else(|e|e.into_inner()).entry(dim.to_owned()).or_default().insert(pos.to_array());
}
pub(crate) fn refresh_local_regular(h:&mut dyn ServerHost,l:LevelRef,pos:IVec3){
    refresh_regular(h,l,pos);
    for d in DIRS {refresh_regular(h,l,pos+d);}
}
fn refresh_regular(h:&mut dyn ServerHost,l:LevelRef,pos:IVec3){
    let q=pos.to_array();
    if !l.is_loaded(&*h,q){return;}
    let Some(st)=l.block_state(&*h,q) else{return;};
    let Some(s)=h.block_state_string(st) else{return;};
    if block_of(&s)!=PIPE{return;}
    let next=crate::fluids::pipe_state_live(&*h,l,pos,Some(&s),IVec3::Y);
    if let Some(n)=h.block_state_id(&next) && n!=st {
        let _=l.set_block(h,q,n,mod_api::BlockUpdateFlags::CLIENTS|mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}
pub(crate) fn settle_regular(h:&mut dyn ServerHost,l:LevelRef){
    let Some(dim)=l.dimension().id(&*h) else{return;};
    let work=REGULAR.lock().unwrap_or_else(|e|e.into_inner()).remove(&dim).unwrap_or_default();
    for q in work {refresh_regular(h,l,IVec3::from_array(q));}
}
pub(crate) fn clear_regular(dim:&str){
    REGULAR.lock().unwrap_or_else(|e|e.into_inner()).remove(dim);
}
pub(crate) fn straight_regular(s:&str)->Option<usize>{
    if block_of(s)!=PIPE{return None;}
    let mut result=None;
    for a in 0..3 {
        let d=kinetics::unit(a);
        let (open,opposite)=(prop(s,dir_name(d)).is_some_and(|v|v!="false"),
                             prop(s,dir_name(-d)).is_some_and(|v|v!="false"));
        if open!=opposite || open&&result.is_some(){return None;}
        if open {result=Some(a);}
    }
    result
}


fn dir_name(d: IVec3) -> &'static str {
    crate::plotsrv::direction_name(d)
}

fn flag(s: &str, k: &str) -> bool {
    prop(s, k) == Some("true")
}

/// `FluidValveBlock.getPipeAxis`: из двух осей поперёк `facing` — первая, а с
/// `axis_along_first` — вторая.
pub(crate) fn pipe_axis(s: &str) -> Option<usize> {
    let (fa, _) = prop(s, "facing").and_then(kinetics::facing_axis)?;
    let along = flag(s, "axis_along_first");
    let mut others = (0..3).filter(|a| *a != fa);
    let first = others.next()?;
    let second = others.next()?;
    Some(if along { second } else { first })
}

/// `SmartFluidPipeBlock.getPipeAxis`: на стене — Y, иначе ось `facing`.
pub(crate) fn smart_axis(s: &str) -> Option<usize> {
    if prop(s, "face") == Some("wall") {
        return Some(1);
    }
    prop(s, "facing").and_then(kinetics::facing_axis).map(|(a, _)| a)
}

/// Фильтр умной трубы `pos` (`FilteringBehaviour`), из данных блок-сущности.
fn filter_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<ItemStack> {
    host.block_entity(level, pos.to_array()).and_then(|be| be.data(host)).and_then(|d| crate::hatch::filter_in(host, &d, FILTER))
}

/// `SmartPipeBehaviour.canPullFluidFrom`: пустой фильтр пропускает всё.
pub(crate) fn smart_accepts(host: &dyn Host, dim: &str, pos: IVec3, fluid: &crate::material_potions::Kind) -> bool {
    let Some(level) = level_of(host, dim) else { return true };
    match filter_at(host, level, pos) {
        Some(f) => crate::filters::test_fluid_kind(host, Some(&f), fluid),
        None => true,
    }
}

pub(crate) fn client_has_filter(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(l) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    filter_at(host, l, pos).is_some()
}

// ───────────────────────── окошко фильтра умной трубы ─────────────────────────

/// `SmartPipeFilterSlot.angleY`.
fn smart_angle(s: &str) -> f32 {
    let f = crate::transport::facing_vec(s).unwrap_or(IVec3::NEG_Z);
    let a = horizontal_angle(f);
    if prop(s, "face") == Some("wall") { a + 180.0 } else { a }
}

/// `SmartPipeFilterSlot.getLocalOffset`.
fn smart_offset(s: &str) -> DVec3 {
    let (y, z) = match prop(s, "face") {
        Some("ceiling") => (0.55, 4.6),
        Some("wall") => (11.4, 0.55),
        _ => (15.45, 4.625),
    };
    let p = rotate_centered_y(voxel(8.0, y, z), smart_angle(s));
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// Наклон окошка по X (`rotate`): на потолке −45°, иначе 45°.
fn smart_tilt(s: &str) -> f32 {
    if prop(s, "face") == Some("ceiling") { -45.0 } else { 45.0 }
}

/// `getScale`: `0.5 · 1.02`.
const SLOT_SCALE: f64 = 0.5 * 1.02;

/// Клиент и сервер: окошко фильтра под точкой `point`: середина и две полуоси в мире.
pub(crate) fn smart_box(s: &str, pos: IVec3, point: [f64; 3]) -> Option<([f64; 3], [[f64; 3]; 2], IVec3)> {
    if block_of(s) != SMART {
        return None;
    }
    let off = smart_offset(s);
    let local = DVec3::from_array(point) - pos.as_dvec3();
    if local.distance(off) >= SLOT_SCALE / 2.0 {
        return None;
    }
    let t = (smart_tilt(s) as f64).to_radians();
    let yaw = (smart_angle(s) as f64).to_radians();
    let turn = |v: DVec3| {
        let (sn, cs) = yaw.sin_cos();
        DVec3::new(v.x * cs + v.z * sn, v.y, -v.x * sn + v.z * cs)
    };
    let half = SLOT_SCALE / 2.0;
    let u = turn(DVec3::X * half);
    let v = turn(DVec3::new(0.0, t.cos(), t.sin()) * half);
    let n = turn(DVec3::new(0.0, -t.sin(), t.cos()));
    let face = if n.y.abs() > 0.5 { IVec3::new(0, n.y.signum() as i32, 0) } else { crate::transport::facing_vec(s).unwrap_or(IVec3::Z) };
    Some(((pos.as_dvec3() + off).to_array(), [u.to_array(), v.to_array()], face))
}

// ───────────────────────── концы труб ─────────────────────────

/// Частичные модели концов (`AllPartialModels.PIPE_ATTACHMENTS`).
fn attachment_models(kind: &str) -> &'static [&'static str] {
    match kind {
        "rim" => &["rim_connector", "rim"],
        "partial_rim" => &["rim"],
        "drain" => &["rim_connector", "drain"],
        "partial_drain" => &["drain"],
        _ => &[],
    }
}

/// Нарисовать концы прямой трубы или трубы в корпусе по соседям (`PipeAttachmentModel`).
pub(crate) fn draw_attachments(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, own: &str) {
    for d in DIRS {
        let n = crate::create::client_state(host, pos + d).unwrap_or_default();
        let kind = if crate::fluids::pipe_block(own) == ENCASED { crate::fluids::encased_attachment(own, &n, d) } else { crate::fluids::straight_attachment(own, &n, d) };
        for m in attachment_models(kind) {
            crate::create::draw_model(draw, &format!("create:block/fluid_pipe/{m}/{}", dir_name(d)), &[], None);
        }
    }
}

// ───────────────────────── ключ и корпус ─────────────────────────

/// Обычная труба в `pos` с концами по соседям (`FluidPipeBlock.updateBlockState`), с осью
/// `axis` как подсказкой.
fn regular_pipe(host: &dyn Host, level: LevelRef, pos: IVec3, axis: IVec3, wet: bool) -> String {
    let s = crate::fluids::pipe_state_live(host, level, pos, None, axis);
    crate::plotsrv::with_prop(&s, "waterlogged", if wet { "true" } else { "false" })
}

/// Ключ без Shift по трубе (`FluidPipeBlock.onWrenched`, `GlassFluidPipeBlock.onWrenched`,
/// `EncasedPipeBlock.onWrenched`). `None` — ключ здесь ничего не делает.
pub(crate) fn wrenched(host: &mut dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, pos: IVec3, face: IVec3, point: DVec3, state: &str) -> Option<InteractionResult> {
    let dim = level.dimension().id(&*host)?;
    let wet = flag(state, "waterlogged");
    match crate::fluids::pipe_block(state) {
        PIPE => {
            // Ось прямой трубы, иначе — сторона ближе всего к точке клика (кроме оси грани).
            let open: Vec<IVec3> = DIRS.iter().copied().filter(|d| prop(state, dir_name(*d)).is_some_and(|v| v != "false")).collect();
            let mut axis = match open.as_slice() {
                [a, rest @ ..] if rest.iter().all(|d| kinetics::axis_sign(*d).0 == kinetics::axis_sign(*a).0) => Some(kinetics::axis_sign(*a).0),
                _ => None,
            };
            let face_axis = kinetics::axis_sign(face).0;
            if axis.is_none() {
                let local = point - pos.as_dvec3();
                let mut best = (f64::MAX, 1);
                for d in [IVec3::Y, IVec3::NEG_Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
                    if kinetics::axis_sign(d).0 == face_axis {
                        continue;
                    }
                    let c = DVec3::splat(0.5) + d.as_dvec3() * 0.5;
                    let dist = c.distance_squared(local);
                    if dist < best.0 {
                        best = (dist, kinetics::axis_sign(d).0);
                    }
                }
                axis = Some(best.1);
            }
            let axis = axis?;
            if face_axis == axis {
                return Some(InteractionResult::Pass);
            }
            let s = format!("{GLASS}[alt=false,axis={},waterlogged={wet}]", AXES[axis]);
            // The upstream checks the original pipe's active interfaces, not
            // waterlogging or merely putting glass in the world/inventory.
            let flowing = !crate::fluids::observed_flow(&dim, pos).is_empty();
            crate::create::set_state_pub(host, &dim, pos.to_array(), &s);
            if flowing && block_of(&crate::transport::state_at(&*host, level, pos)) == GLASS {
                crate::advancements::award(host, player, crate::advancements::Builtin::GlassPipe);
            }
            Some(InteractionResult::SuccessServer)
        }
        GLASS => {
            // `AxisPipeBlock.toRegularPipe`.
            let axis = kinetics::unit(prop(state, "axis").and_then(|a| AXES.iter().position(|x| *x == a)).unwrap_or(1));
            let s = regular_pipe(&*host, level, pos, axis, wet);
            crate::create::set_state_pub(host, &dim, pos.to_array(), &s);
            Some(InteractionResult::SuccessServer)
        }
        ENCASED => {
            // Корпус снимается: обычная труба с теми же открытыми сторонами, дальше — по соседям.
            let first = DIRS.iter().copied().find(|d| flag(state, dir_name(*d))).unwrap_or(IVec3::Y);
            let s = regular_pipe(&*host, level, pos, first, false);
            crate::create::set_state_pub(host, &dim, pos.to_array(), &s);
            Some(InteractionResult::SuccessServer)
        }
        _ => None,
    }
}

/// Медный корпус по трубе (`EncasableBlock.tryEncase` → `EncasedPipeBlock.handleEncasing`;
/// `AxisPipeBlock.useItemOn`): открытые стороны переносятся. Корпус не тратится, как в Create.
pub(crate) fn encase_takes(state: &str, held: &str) -> bool {
    encased_by(held).is_some() && matches!(block_of(state), PIPE | GLASS)
}

/// Труба в корпусе `held`.
fn encased_by(held: &str) -> Option<String> {
    if held == "create:copper_casing" {
        return Some(ENCASED.to_owned());
    }
    let casing = kinetics::casing_of_item(held)?;
    let block = format!("{}_encased_fluid_pipe", kinetics::casing_name(casing));
    crate::addons::loconautics::pipe(&block).then_some(block)
}

pub(crate) fn encase(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, state: &str) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let open = |d: IVec3| match block_of(state) {
        GLASS => prop(state, "axis").and_then(|a| AXES.iter().position(|x| *x == a)) == Some(kinetics::axis_sign(d).0),
        _ => prop(state, dir_name(d)).is_some_and(|v| v != "false"),
    };
    let held = click.stack.map(|s| s.item().id(&*host).to_string())?;
    let encased = encased_by(&held)?;
    let mut s = format!("{encased}[");
    for (i, d) in DIRS.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{}={}", dir_name(*d), open(*d)));
    }
    s.push(']');
    crate::create::set_state_pub(host, &dim, click.pos, &s);
    // `playEncaseSound`; `AxisPipeBlock` ставит корпус молча.
    if block_of(state) == PIPE
        && let Some(level) = level_of(&*host, &dim)
    {
        let sound = if encased == ENCASED { "minecraft:block.copper.place" } else { "minecraft:block.netherite_block.place" };
        let at = IVec3::from_array(click.pos).as_dvec3() + 0.5;
        let _ = level.play_sound(host, sound, at.to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
    }
    Some(InteractionResult::Success)
}

// ───────────────────────── блок-сущности ─────────────────────────

struct Pipes;

#[mod_api::horizon_part]
impl BlockEntityPart for Pipes {
    fn pre_remove_side_effects(&self, _: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::PreRemoveSideEffectsEvent<'_>) { crate::brackets::drops(e); }
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Стеклянная труба: запомнить жидкость в потоке, чтобы клиент её нарисовал.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let pos = IVec3::from_array(e.pos);
        let Some(level) = level_of(&*host, &dim) else { return };
        if block_of(&crate::transport::state_at(&*host, level, pos)) != GLASS {
            return;
        }
        let now = crate::fluids::observed_rich_flow(&dim, pos).into_iter().next();
        let old = match e.entity.nbt.get(&FLOW.into()) {
            Some(Tag::String(s)) => crate::material_potions::Kind::from_tag(s.to_string_lossy(),e.entity.nbt.get(&"PbFlowComponents".into())),
            _ => None,
        };
        if now != old {
            e.entity.nbt.remove(&"PbFlowComponents".into());
            if let Some(f)=now {
                e.entity.nbt.insert(FLOW.into(),Tag::String(f.id().into()));
                if let Some(d)=f.tag() { e.entity.nbt.insert("PbFlowComponents".into(),d); }
            } else { e.entity.nbt.remove(&FLOW.into()); }
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in [FLOW, "PbFlowComponents", FILTER, crate::brackets::KEY] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), v.clone());
            }
        }
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let pos = IVec3::from_array(e.pos);
        let draw = &mut *e.draw;
        draw.still();
        crate::brackets::render(host, draw, &e.entity.nbt);
        draw_attachments(host, draw, pos, &s);
        match block_of(&s) {
            // `TransparentStraightPipeRenderer`: поток радиусом 3/16 вдоль оси.
            GLASS => {
                let Some(Tag::String(f)) = e.entity.nbt.get(&FLOW.into()) else { return };
                let axis = prop(&s, "axis").and_then(|a| AXES.iter().position(|x| *x == a)).unwrap_or(1);
                let r = 3.0 / 16.0;
                let mut b = [0.5 - r, 0.5 - r, 0.5 - r, 0.5 + r, 0.5 + r, 0.5 + r];
                b[axis] = 0.0;
                b[axis + 3] = 1.0;
                if let Some(f)=crate::material_potions::Kind::from_tag(f.to_string_lossy(),e.entity.nbt.get(&"PbFlowComponents".into())) {
                    crate::fluids::draw_rich(host,draw,&f,1000,b);
                }
            }
            // `FilteringRenderer`: предмет фильтра в окошке.
            SMART => {
                let Some(item) = crate::hatch::filter_in(host, &e.entity.nbt, FILTER).filter(|_| crate::createui::filter_near(host, e.pos)) else { return };
                let id = item.item().id(host).to_string();
                let block3d = crate::beltinv::item_is_3d(host, &id, item.item());
                draw.push();
                draw.translate(smart_offset(&s).as_vec3().to_array());
                draw.rotate_about([0.0, 1.0, 0.0], smart_angle(&s), [0.0; 3]);
                draw.rotate_about([1.0, 0.0, 0.0], smart_tilt(&s), [0.0; 3]);
                let k = SLOT_SCALE as f32 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
                draw.scale([k; 3]);
                draw.translate([0.0, 0.0, (if block3d { 0.0 } else { -0.15 }) + crate::transport::custom_z_offset(&id)]);
                draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, 0);
                draw.pop();
            }
            _ => {}
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for Pipes {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let name = level.state_string(e.state)?;
        if block_of(&name) != SMART {
            return None;
        }
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = crate::create::direction_vec(c.face);
        // `FaceAttachedHorizontalDirectionalBlock.getStateForPlacement`: по взгляду.
        let look = crate::packager::ordered_by_nearest(c.yaw, c.pitch);
        let horiz = crate::packager::ordered_by_nearest(c.yaw, 0.0)[0];
        let _ = face;
        // `FaceAttachedHorizontalDirectionalBlock.getStateForPlacement`: первое направление
        // взгляда (умная труба стоит где угодно, `canSurvive` всегда да).
        let d = look[0];
        let (mut attach, mut facing) = if d.y > 0 {
            ("ceiling", horiz)
        } else if d.y < 0 {
            ("floor", horiz)
        } else {
            ("wall", -d)
        };
        // Предпочитаемая ось по соседям, к которым можно подключиться.
        let read = |q: IVec3| level.block_state(q.to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        let mut preferred: Option<usize> = None;
        for d in DIRS {
            if !crate::fluids::attaches(&read(pos + d), d) {
                continue;
            }
            let a = kinetics::axis_sign(d).0;
            if preferred.is_some_and(|p| p != a) {
                preferred = None;
                break;
            }
            preferred = Some(a);
        }
        if preferred == Some(1) {
            attach = "wall";
            facing = -facing;
        } else if let Some(a) = preferred {
            if attach == "wall" {
                attach = "floor";
            }
            for d in look.iter() {
                if kinetics::axis_sign(*d).0 == a {
                    facing = -*d;
                }
            }
        }
        if facing.y != 0 {
            facing = horiz;
        }
        let wet = crate::fluids::placed_in_water(level, pos);
        let s = format!("{SMART}[face={attach},facing={},waterlogged={wet}]", dir_name(facing));
        Some(level.block_state_id(&s))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
        if encase_takes(&s, &held) {
            return encase(host, e.click, &s);
        }
        None
    }
}

struct RegularPipeItem;
#[mod_api::horizon_part]
impl mod_api::ItemPart for RegularPipeItem {
    fn on_block_placed_by(&self,h:&mut dyn ServerHost,e:&mut mod_api::OnBlockPlacedByEvent<'_>){
        if let Some(p)=e.placer && let Some(l)=p.entity().level(&*h) {
            refresh_local_regular(h,l,IVec3::from_array(e.pos));
        }
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    let i=r.item_key(PIPE);
    r.item_part(i,RegularPipeItem);
    let bolted = crate::addons::loconautics::pipe_blocks();
    let bolted: Vec<&str> = bolted.iter().map(String::as_str).collect();
    let bolted = r.block_entity_type("loconautics:encased_fluid_pipe").blocks(&bolted).build();
    if let Err(e) = r.block_entity_part(&bolted, Pipes) {
        eprintln!("physblock: bolted pipes not registered: {e:?}");
    }
    let ty = r.block_entity_type("create:glass_fluid_pipe").blocks(&[GLASS, ENCASED, SMART]).build();
    if let Err(e) = r.block_entity_part(&ty, Pipes) {
        eprintln!("physblock: pipes not registered: {e:?}");
    }
    let _ = VALVE;
}
