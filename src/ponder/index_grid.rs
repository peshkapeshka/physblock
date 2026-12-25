//! Ponder 1.0.82 PonderIndexScreen and Catnip CenteredHorizontalLayoutHelper.
//! Native coordinates use integer GUI centres, 28px boxes with 8px gaps;
//! the actual 20px button origin is inset by four. Preserve a margin on
//! Horizon's viewports smaller than the original 250x150 minimum.
#[derive(Debug)]
pub(super) struct IndexGrid {
    pub items: Vec<(usize, [f32; 2])>,
    pub page: usize,
    pub pages: usize,
    pub prev: [f32; 2],
    pub next: [f32; 2],
}
impl IndexGrid {
    /// Preserve the installed Back position when unambiguous. A narrow viewport
    /// can force the left page arrow into it; never assign both actions one hit.
    pub(super) fn back(&self, [w, h]: [f32; 2]) -> [f32; 2] {
        let intersects =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 22. && (a[1] - b[1]).abs() < 22.;
        let allowed = |a: [f32; 2]| {
            a[0] >= 0.
                && a[1] >= 0.
                && a[0] + 20. <= w
                && a[1] + 20. <= h
                && self.items.iter().all(|(_, b)| !intersects(a, *b))
                && (self.pages == 1 || [self.prev, self.next].iter().all(|b| !intersects(a, *b)))
        };
        let origin = [20., h - 51.];
        if allowed(origin) {
            return origin;
        }
        // Look near the original button first. A one-pixel art overlap must
        // not fling Back to the top of the screen and hide the locale header.
        // The closest free position in a region of axis-aligned rectangles
        // is at an original coordinate or an obstacle edge, not an arbitrary
        // intermediate pixel. Evaluate the few distinct row/column edges.
        let mut xs = vec![origin[0] as i32, 2, w as i32 - 22];
        let mut ys = vec![origin[1] as i32, h as i32 - 22];
        let navigation = (self.pages != 1).then_some([self.prev, self.next]);
        for p in self
            .items
            .iter()
            .map(|(_, p)| *p)
            .chain(navigation.into_iter().flatten())
        {
            xs.extend([p[0] as i32 - 22, p[0] as i32 + 22]);
            ys.extend([p[1] as i32 - 22, p[1] as i32 + 22]);
        }
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();
        let mut best = None;
        for &y in &ys {
            if y < (h * 0.5) as i32 {
                continue;
            }
            for &x in &xs {
                let a = [x as f32, y as f32];
                let dy = y - origin[1] as i32;
                let score = (x - 20) * (x - 20) + dy * dy;
                if best.is_none_or(|(s, _)| score < s) && allowed(a) {
                    best = Some((score, a));
                }
            }
        }
        if let Some((_, a)) = best {
            return a;
        }
        if allowed([4., 4.]) {
            return [4., 4.];
        }
        [0., 0.]
    }
}
pub(super) fn grid(size: [f32; 2], count: usize, wanted: usize) -> IndexGrid {
    let [w, h] = size.map(|v| (if v.is_finite() { v } else { 0. }).clamp(0., 32768.) as i32);
    let aw = (w - 180).clamp(250, 400).min((w - 24).max(28));
    let ah = (h - 140).clamp(150, 300).min((h - 64).max(28));
    let cols = ((aw + 8) / 36).max(1) as usize;
    let maxrows = ((ah + 8) / 36).max(1) as usize;
    let cap = cols * maxrows;
    let pages = count.div_ceil(cap).max(1);
    let page = wanted.min(pages - 1);
    let start = page * cap;
    let n = (count - start).min(cap);
    let rows = n.div_ceil(cols).clamp(1, maxrows);
    let (cx, cy) = (w / 2, h / 2);
    let ay = cy - ah / 2 + ah + 10;
    let mut out = IndexGrid {
        items: Vec::with_capacity(n),
        pages,
        page,
        prev: [(cx - 100).max(1) as f32, ay as f32],
        next: [(cx + 80).min(w - 21).max(1) as f32, ay as f32],
    };
    let mut ix = start;
    for row in 0..rows {
        let in_row = n / rows + usize::from(row < n % rows);
        if in_row == 0 {
            continue;
        }
        let left = cx - ((36 * in_row as i32 - 8) / 2) + 4;
        let top = cy - ((36 * rows as i32 - 8) / 2) + 4;
        for col in 0..in_row {
            out.items.push((
                ix,
                [
                    (left + 36 * col as i32) as f32,
                    (top + 36 * row as i32) as f32,
                ],
            ));
            ix += 1;
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_414_uses_balanced_original_rows_and_all_pages_are_distinct() {
        let g = grid([414., 247.], 24, 0);
        assert_eq!(g.pages, 1);
        assert_eq!(g.items.first(), Some(&(0, [107., 59.])));
        for y in [59., 95., 131., 167.] {
            assert_eq!(g.items.iter().filter(|(_, p)| p[1] == y).count(), 6);
        }
        let mut seen = vec![];
        for i in 0..6 {
            let p = grid([414., 247.], 161, i);
            assert_eq!((p.page, p.pages), (i, 6));
            seen.extend(p.items.iter().map(|(id, _)| *id));
        }
        assert_eq!(seen, (0..161).collect::<Vec<_>>());
        assert_eq!(grid([414., 247.], 161, usize::MAX).page, 5);
        let paged = grid([414., 247.], 29, 1);
        assert_eq!(paged.items, [(28, [197., 113.])]);
        assert_eq!((paged.prev, paged.next), ([107., 208.], [287., 208.]));
    }
    #[test]
    fn constrained_gui_keeps_buttons_on_screen_and_does_not_truncate_161_routes() {
        for size in [[236., 196.], [190., 247.], [120., 140.]] {
            let first = grid(size, 161, 0);
            assert!(first.pages > 1);
            let mut seen = vec![];
            for n in 0..first.pages {
                let g = grid(size, 161, n);
                for (id, p) in g.items {
                    assert!(
                        p[0] >= 0. && p[0] + 20. <= size[0] && p[1] >= 0. && p[1] + 20. <= size[1]
                    );
                    seen.push(id);
                }
                for p in [g.prev, g.next] {
                    assert!(
                        p[0] >= 0. && p[0] + 20. <= size[0] && p[1] >= 0. && p[1] + 20. <= size[1]
                    );
                }
            }
            assert_eq!(seen, (0..161).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod routing_tests {
    use super::super::{Activate, Page, Topic, Ui, activate, buttons, current};
    #[test]
    fn active_back_and_pagination_never_intercept_item_hits_on_narrow_displays() {
        for size in [[190., 247.], [236., 196.], [120., 140.], [414., 247.]] {
            let pages = super::grid(size, crate::ponder_story::subjects().len(), 0).pages;
            for page in 0..pages {
                let all = buttons(Page::index_at(page), size);
                for (i, (a, _, _)) in all.iter().enumerate() {
                    for (b, _, _) in &all[i + 1..] {
                        assert!(
                            (a[0] - b[0]).abs() >= 20. || (a[1] - b[1]).abs() >= 20.,
                            "{size:?} {page} {a:?} {b:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn real_index_buttons_cover_unshown_subjects_without_changing_story_navigation() {
        let size = [190., 247.];
        let first = buttons(Page::Index, size);
        let p = first.iter().find(|(_, a, _)| *a == Activate::Next).unwrap();
        assert!(p.2);
        let mut u = Ui {
            size,
            page: Some(Page::Index),
            ..Ui::default()
        };
        activate(&mut u, p.1);
        u.page = u.pending.take();
        assert_eq!(u.page, Some(Page::IndexPage(1)));
        let pages = super::grid(size,crate::ponder_story::subjects().len(),0).pages;
        let target=(1..pages).find(|&i|buttons(Page::index_at(i),size).iter()
            .any(|(_,a,on)| *a==Activate::Subject("create:vertical_gearbox") && *on)).unwrap();
        for _ in 1..target {
            activate(&mut u,Activate::Next);
            u.page=u.pending.take();
        }
        assert_eq!(u.page,Some(Page::index_at(target)));
        let last = buttons(u.page.unwrap(), size);
        let prior = last
            .iter()
            .find(|(_, a, _)| *a == Activate::Previous)
            .unwrap();
        assert!(prior.2);
        assert!(
            last.iter()
                .any(|(_, a, on)| *a == Activate::Subject("create:vertical_gearbox") && *on)
        );
        activate(&mut u, Activate::Subject("create:vertical_gearbox"));
        u.page = u.pending.take();
        assert_eq!(current(u.page.unwrap()).unwrap().1.id, "gearbox");
        activate(&mut u, Activate::Back);
        u.page = u.pending.take();
        assert_eq!(u.page, Some(Page::index_at(target)));
        activate(&mut u, prior.1);
        assert_eq!(u.pending, Some(Page::index_at(target-1)));
        assert_eq!(
            current(Page::Story("create:stressometer", 0)).unwrap().1.id,
            "stressometer"
        );
        assert!(
            buttons(Page::Tag(Topic(0)), [414., 247.])
                .iter()
                .any(|(_, a, on)| *a == Activate::Subject("create:vertical_gearbox") && *on)
        );
    }
}
