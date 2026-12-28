//! Create (MIT) — AssemblyException, IDisplayAssemblyExceptions; Ponder catnip (MIT) — TooltipHelper.
//! Почему постройка не собралась: запись в блок-сущности механизма и подсказка под прицелом
//! (видна и без очков) на языке игрока.

use super::*;
use mod_api::{Compound, Tag};

const KEY: &str = "LastException";
/// Первый знак ошибки Create в общем `Result<_, String>`; остальные отказы Create молчаливы.
const MARK: char = '\u{1}';
const SEP: char = '\u{1f}';

/// Ошибка `create.gui.assembly.exception.<key>`.
pub(crate) fn error(key: &str, args: &[String]) -> String {
    let mut s = format!("{MARK}{key}");
    for a in args {
        s.push(SEP);
        s.push_str(a);
    }
    s
}

/// Клетка блока, как её видит игрок (у блока тела — место в мире).
fn seen(p: IVec3) -> IVec3 {
    plot::seen_center(p).floor().as_ivec3()
}

pub(crate) fn unmovable(p: IVec3, block: &str) -> String {
    let p = seen(p);
    error("unmovableBlock", &[p.x.to_string(), p.y.to_string(), p.z.to_string(), block.to_owned()])
}

pub(crate) fn unloaded(p: IVec3) -> String {
    let p = seen(p);
    error("chunkNotLoaded", &[p.x.to_string(), p.y.to_string(), p.z.to_string()])
}

/// Запомнить итог сборки у механизма: ошибка Create записывается, успех её стирает.
pub(crate) fn record(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, result: &Result<(), String>) {
    let text = match result {
        Ok(()) => "",
        Err(e) => match e.strip_prefix(MARK) {
            Some(t) => t,
            None => return,
        },
    };
    let Some(be) = host.block_entity(level, arr_i(pos)) else { return };
    let old = be.data(&*host).as_ref().map(stored).unwrap_or_default();
    if old == text {
        return;
    }
    let mut data = Compound::new();
    data.insert(KEY.into(), Tag::String(text.into()));
    if be.merge_data(host, data).is_ok() {
        host.block_entity_sync(arr_i(pos));
    }
}

/// Ключ и слова ошибки Create; None — отказ без объяснения.
pub(crate) fn parts(e: &str) -> Option<(String, Vec<String>)> {
    let mut p = e.strip_prefix(MARK)?.split(SEP);
    Some((p.next()?.to_owned(), p.map(str::to_owned).collect()))
}

fn stored(c: &Compound) -> String {
    match c.get(&KEY.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

/// `AssemblyException.getPosition` of a machine's last failure: none failed, no place, or the place.
pub(crate) fn position(c: &Compound) -> Option<Option<IVec3>> {
    let text = stored(c);
    if text.is_empty() {
        return None;
    }
    let mut p = text.split(SEP);
    let placed = matches!(p.next(), Some("unmovableBlock" | "chunkNotLoaded"));
    let v: Vec<i32> = p.map_while(|a| a.parse().ok()).take(3).collect();
    Some((placed && v.len() == 3).then(|| IVec3::new(v[0], v[1], v[2])))
}

/// Ключ для клиента.
pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let t = nbt.get(&KEY.into())?;
    let mut c = Compound::new();
    c.insert(KEY.into(), t.clone());
    Some(c)
}

fn fill(text: &str, args: &[String]) -> String {
    args.iter().enumerate().fold(text.to_owned(), |t, (i, a)| t.replace(&format!("%{}$s", i + 1), a))
}

/// `TooltipHelper.cutTextComponent`: строки не шире 200, `_слово_` — белым, прочее серым.
/// Строка — куски с цветом подсветки.
pub(crate) fn cut(text: &str, width: &dyn Fn(&str) -> f32) -> Vec<Vec<(String, bool)>> {
    let mut out = Vec::new();
    let mut lit = false;
    for part in text.split('\n') {
        let (mut line, mut w): (Vec<(String, bool)>, f32) = (Vec::new(), 0.0);
        for word in part.split_inclusive(' ') {
            let plain = word.replace('_', "");
            let ww = width(&plain);
            if w > 0.0 && w + ww > 200.0 {
                out.push(std::mem::take(&mut line));
                w = 0.0;
            }
            w += ww;
            for (i, piece) in word.split('_').enumerate() {
                if i > 0 {
                    lit = !lit;
                }
                if piece.is_empty() {
                    continue;
                }
                match line.last_mut() {
                    Some((t, l)) if *l == lit => t.push_str(piece),
                    _ => line.push((piece.to_owned(), lit)),
                }
            }
        }
        out.push(line);
    }
    out
}

/// Подсказка (`addExceptionToTooltip`): заголовок и строки с кусками (текст, подсвечен).
pub(crate) fn tooltip(host: &dyn ClientHost, pos: IVec3, width: &dyn Fn(&str) -> f32) -> Option<(String, Vec<Vec<(String, bool)>>)> {
    let level = host.local_player()?.entity().level(host)?;
    let data = host.block_entity(level, arr_i(pos))?.data(host)?;
    let raw = stored(&data);
    // `BoreheadBearingBlockEntity.addExceptionToTooltip`: хранилище полно.
    if raw.is_empty() && matches!(data.get(&crate::borehead::STALLED.into()), Some(Tag::Int(v)) if *v != 0) {
        let t = |k: &str| host.translate(&format!("offroad.exceptions.borehead_bearing.{k}"));
        return Some((t("too_many_items")?, cut(&t("too_many_items_description")?, width)));
    }
    let mut parts = raw.split(SEP).map(str::to_owned);
    let key = parts.next().filter(|k| !k.is_empty())?;
    let mut args: Vec<String> = parts.collect();
    if key == "unmovableBlock"
        && let Some(id) = args.get_mut(3)
    {
        let name = host.translate(&crate::displaylink::block_name_key(host, id));
        if let Some(n) = name {
            *id = n;
        }
    }
    let text = ["create", "simulated"].iter().find_map(|ns| host.translate(&format!("{ns}.gui.assembly.exception.{key}"))).or_else(|| host.translate(&key))?;
    Some((host.translate("create.gui.assembly.exception")?, cut(&fill(&text, &args), width)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_highlight() {
        let e = unmovable(IVec3::new(1, -2, 3), "minecraft:bedrock");
        assert_eq!(e, "\u{1}unmovableBlock\u{1f}1\u{1f}-2\u{1f}3\u{1f}minecraft:bedrock");
        assert_eq!(fill("(%4$s) [%1$s,%2$s]", &["1".into(), "2".into(), "3".into(), "x".into()]), "(x) [1,2]");
        let w = |s: &str| s.chars().count() as f32 * 10.0;
        let lines = cut("a _Red Contact_ on side\nend", &w);
        assert_eq!(lines[0], vec![("a ".into(), false), ("Red Contact".into(), true), (" on ".into(), false)]);
        assert_eq!(lines[1], vec![("side".into(), false)]);
        assert_eq!(lines[2], vec![("end".into(), false)]);
    }
}
