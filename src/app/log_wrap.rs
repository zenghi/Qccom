//! Map virtual display rows back to log records. Only lines that actually
//! wrap need an entry. Measure visible text with the same galley we paint.
use super::*;

#[derive(Default)]
pub(super) struct WrapIndex {
    key: Option<(u32, u32, ViewMode, bool, bool, bool)>,
    base: u64,
    removed: usize,
    // Absolute logical row and cumulative number of continuation rows.
    extra: VecDeque<(u64, usize)>,
}
impl WrapIndex {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn prepare(&mut self, settings: &Settings, width: f32, base: u64, filtered: bool, count: usize) {
        let key = (width.to_bits(), settings.font_size.to_bits(), settings.view, settings.show_ts, settings.show_delta, filtered);
        if self.key != Some(key) || base < self.base {
            self.reset();
            self.key = Some(key);
        }
        self.base = base;
        while self.extra.front().is_some_and(|e| e.0 < base) {
            self.removed = self.extra.pop_front().unwrap().1;
        }
        while self.extra.back().is_some_and(|e| e.0 >= base + count as u64) {
            self.extra.pop_back();
        }
    }
    pub fn start(&self, row: usize) -> usize {
        let i = self.extra.partition_point(|p| p.0 < self.base + row as u64);
        row + if i == 0 { 0 } else { self.extra[i - 1].1 - self.removed }
    }
    pub fn logical(&self, y: usize) -> usize {
        let i = self.extra.partition_point(|p| (p.0 - self.base) as usize + (p.1 - self.removed) < y);
        let before = if i == 0 { 0 } else { self.extra[i - 1].1 - self.removed };
        self.extra.get(i).map_or(y - before, |p| (y - before).min((p.0 - self.base) as usize))
    }
    pub fn measure(&mut self, row: usize, lines: usize) -> bool {
        let id = self.base + row as u64;
        let i = self.extra.partition_point(|e| e.0 < id);
        let before = if i == 0 { self.removed } else { self.extra[i - 1].1 };
        let old = self.extra.get(i).filter(|p| p.0 == id).map_or(0, |p| p.1 - before);
        let new = lines.saturating_sub(1);
        if new == old {
            return false;
        }
        if old != 0 {
            self.extra.remove(i);
        }
        for (_, v) in self.extra.range_mut(i..) {
            *v = *v - old + new;
        }
        if new != 0 {
            self.extra.insert(i, (id, before + new));
        }
        true
    }
}
#[test]
fn visual_rows_follow_edits_and_eviction() {
    let mut map = WrapIndex::default();
    map.measure(3, 2);
    map.measure(1, 3);
    assert_eq!((0..7).map(|v| map.logical(v)).collect::<Vec<_>>(), [0, 1, 1, 1, 2, 3, 3]);
    map.measure(1, 1);
    assert_eq!(map.start(4), 5);
    assert_eq!(map.logical(4), 3);
    let s = Settings::default();
    map.prepare(&s, 300., 0, false, 5);
    map.measure(1, 3);
    map.measure(3, 2);
    map.prepare(&s, 300., 2, false, 5);
    assert_eq!(map.start(2), 3);
    assert_eq!(map.logical(2), 1);
    map.prepare(&s, 400., 2, false, 5);
    assert_eq!(map.start(2), 2);
}
