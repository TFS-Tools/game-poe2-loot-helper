//! Finds the game's item card in a picture of the screen, by the two ends of its title bar, and in it the row of
//! each modifier, by its text. Only a small copy of the screen is needed: a quarter of the size the game has on a
//! screen 2160 pixels high. There the result does not depend on the screen, on colours or on single pixels.
use crate::{Head, Look, Picture};
use ab_glyph::{point, Font, FontVec, ScaleFont};
use base::types::Rarity;

/// One pixel of the small picture = this many pixels on a screen 2160 pixels high.
const PIXEL: f32 = 4.0;
/// Height of the small picture for a whole screen.
pub const HEIGHT: usize = 540;
/// Size of the text and distance of the rows on the card, for a screen 2160 pixels high.
const TEXT: f32 = 38.4;
const ROW: f32 = 44.6;

/// Brightness of a picture, row by row.
pub struct Small {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Places in pixels of a screen 2160 pixels high, from the left and upper edge of the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Lower edge of the title bar.
    pub head: f32,
    /// Middle of the row for each line of text; None = not on the card.
    pub rows: Vec<Option<f32>>,
    /// The same for each property of the item ("Armour: 90").
    pub properties: Vec<Option<f32>>,
    /// Middle of each bar between two parts of the card.
    pub bars: Vec<f32>,
    /// Distance of two rows.
    pub row: f32,
    /// The rows are without the possible ranges (Alt is not pressed).
    pub short: bool,
    /// How well the two ends of the title bar fit; 2 = the same pictures.
    pub title: f32,
    /// How well the best line of text fits; 1 = the same picture.
    pub text: f32,
}

impl Found {
    /// The text of the item is on the card.
    pub fn sure(&self) -> bool {
        self.text >= TEXT_SURE || self.rows.is_empty() && self.likely()
    }

    /// It is an item card, perhaps of another item.
    pub fn likely(&self) -> bool {
        self.title >= TITLE_SURE
    }
}

/// A small picture to look for, with its mean brightness already taken away.
struct Pattern {
    w: usize,
    h: usize,
    pixels: Vec<i32>,
    size: f32,
}

impl Pattern {
    fn new(w: usize, h: usize, values: &[f32]) -> Self {
        let mean = values.iter().sum::<f32>() / values.len().max(1) as f32;
        let pixels: Vec<i32> = values.iter().map(|v| (v - mean).round() as i32).collect();
        let size = pixels.iter().map(|p| (p * p) as f32).sum::<f32>().sqrt();
        Pattern { w, h, pixels, size }
    }

    /// As the small picture shows it if it begins (dx, dy) pixels after the edge of a small pixel. Without the first
    /// row and column, which are only partly covered.
    fn from_picture(p: &Picture, dx: usize, dy: usize) -> Self {
        let k = PIXEL as usize;
        let (from_x, from_y) = (k - dx, k - dy);
        let (w, h) = ((p.width as usize - from_x) / k, (p.height as usize - from_y) / k);
        let light = |x: usize, y: usize| p.rgba[(y * p.width as usize + x) * 4..][..3].iter().max().copied().unwrap_or(0) as f32;
        let mean = |i: usize| (0..k * k).map(|n| light(from_x + i % w * k + n % k, from_y + i / w * k + n / k)).sum::<f32>() / (k * k) as f32;
        Pattern::new(w, h, &(0..w * h).map(mean).collect::<Vec<_>>())
    }
}

/// How well the pattern fits here: 1 = the same picture, also if it is brighter or darker.
fn likeness(s: &Small, p: &Pattern, x: usize, y: usize) -> f32 {
    if x + p.w > s.width || y + p.h > s.height || p.size == 0.0 {
        return 0.0;
    }
    let (mut sum, mut squares, mut both) = (0i32, 0i32, 0i32);
    for (row, want) in p.pixels.chunks_exact(p.w).enumerate() {
        for (a, b) in s.pixels[(y + row) * s.width + x..][..p.w].iter().zip(want) {
            let a = i32::from(*a);
            sum += a;
            squares += a * a;
            both += a * b;
        }
    }
    let n = (p.w * p.h) as f32;
    let spread = squares as f32 - sum as f32 * sum as f32 / n;
    if spread < n * 4.0 { 0.0 } else { both as f32 / (spread.sqrt() * p.size) }
}

/// The exact place of the best fit between whole pixels.
fn between(before: f32, best: f32, after: f32) -> f32 {
    let curve = before - 2.0 * best + after;
    if curve < -1e-6 { (0.5 * (before - after) / curve).clamp(-0.5, 0.5) } else { 0.0 }
}

/// The same picture at each place between two small pixels: [dy * STEPS + dx].
struct Shifted(Vec<Pattern>);

const STEPS: usize = PIXEL as usize;

impl Shifted {
    fn new(p: &Picture) -> Self {
        Shifted((0..STEPS * STEPS).map(|i| Pattern::from_picture(p, i % STEPS, i / STEPS)).collect())
    }

    /// In the middle between two pixels: never far from the real place.
    fn middle(&self) -> &Pattern {
        &self.0[STEPS / 2 * STEPS + STEPS / 2]
    }

    /// The best place around this one: how well it fits, and x and y in pixels of the screen.
    fn best(&self, s: &Small, xs: std::ops::RangeInclusive<usize>, ys: std::ops::RangeInclusive<usize>) -> (f32, usize, usize) {
        let mut best = (0.0, 0, 0);
        for (i, p) in self.0.iter().enumerate() {
            for y in ys.clone() {
                for x in xs.clone() {
                    let l = likeness(s, p, x, y);
                    if l > best.0 {
                        best = (l, screen(x) + i % STEPS, screen(y) + i / STEPS);
                    }
                }
            }
        }
        best
    }
}

/// Where a picture begins if its pattern, which is without the first column, is at this small pixel.
fn screen(small: usize) -> usize {
    small.saturating_sub(1) * STEPS
}

struct Ends {
    left: Shifted,
    right: Shifted,
    width: f32,
    height: f32,
    /// So much of the upper part is not in the patterns.
    cut: u32,
}

/// At the upper edge of the screen, the game puts the first pixels of the title bar above it.
const CUT: u32 = 20;

impl Ends {
    fn new(h: &Head, cut: u32) -> Self {
        let lower = |p: &Picture| Shifted::new(&Picture { width: p.width, height: p.height - cut, rgba: p.rgba[(cut * p.width * 4) as usize..].to_vec() });
        Ends { left: lower(&h.left), right: lower(&h.right), width: h.right.width as f32, height: h.left.height as f32, cut }
    }
}

pub struct Finder {
    ends: Vec<(Rarity, Ends)>,
    /// The bars between the parts of a card.
    bars: Vec<(Rarity, Shifted)>,
    font: Option<FontVec>,
}

/// Empty rows above and below a bar.
const AROUND_BAR: u32 = 8;

/// The bar as it is on a dark card, with some empty room above and below.
fn bar(line: &Picture) -> Picture {
    let empty = vec![0; (AROUND_BAR * line.width * 4) as usize];
    let dark = line.rgba.as_chunks::<4>().0.iter().flat_map(|c| [0, 1, 2, 3].map(|i| if i < 3 { (u16::from(c[i]) * u16::from(c[3]) / 255) as u8 } else { 255 }));
    let rgba = empty.iter().copied().chain(dark).chain(empty.iter().copied()).collect();
    Picture { width: line.width, height: line.height + 2 * AROUND_BAR, rgba }
}

impl Finder {
    pub fn new(look: &Look) -> Self {
        let ends = [Rarity::Normal, Rarity::Magic, Rarity::Rare, Rarity::Unique].into_iter().flat_map(|r| {
            let f = look.frame(r);
            [&f.double, &f.single].into_iter().flat_map(move |h| [0, CUT].map(|cut| (r, Ends::new(h, cut))))
        });
        let bars = [Rarity::Normal, Rarity::Magic, Rarity::Rare, Rarity::Unique].map(|r| (r, Shifted::new(&bar(&look.frame(r).line))));
        Finder { ends: ends.collect(), bars: bars.into(), font: FontVec::try_from_vec(look.font.clone()).ok() }
    }

    /// The best place for the card of an item of this rarity that the mouse (in small pixels) points at; see
    /// `Found::sure`. `lines`: the modifiers of the item, `properties`: what is above them.
    pub fn find(&self, s: &Small, rarity: Rarity, mouse: (f32, f32), lines: &[String], properties: &[String]) -> Option<Found> {
        let rarity = if rarity == Rarity::Relic { Rarity::Unique } else { rarity };
        let mut all: Vec<Found> = self.ends.iter().filter(|(r, _)| *r == rarity).flat_map(|(_, e)| titles(s, e, mouse)).collect();
        all.sort_by(|a, b| b.title.total_cmp(&a.title));
        // Other things on the screen can look like a title bar: the text of the item decides.
        let mut best: Option<Found> = None;
        for mut found in all.into_iter().take(6) {
            found.text = self.find_rows(s, &mut found, lines);
            let sure = found.sure();
            if sure || best.is_none() {
                best = Some(found);
            }
            if sure {
                break;
            }
        }
        let mut found = best?;
        if !found.sure() {
            // The best places of the lines are only by chance.
            found.rows.fill(None);
        }
        let last = found.rows.iter().flatten().fold(found.head + ROW, |a, b| a.max(*b));
        found.bottom = lower_edge(s, &found, last + ROW * 0.5).unwrap_or(last + ROW * 0.8);
        if found.sure() {
            if let Some(font) = &self.font {
                let first = found.rows.iter().flatten().copied().fold(found.bottom, f32::min);
                found.properties = place(s, &found, font, properties, first - ROW * 0.5).rows;
            }
        }
        found.bars = self.bars.iter().filter(|b| b.0 == rarity).flat_map(|b| find_bars(s, &found, &b.1)).collect();
        Some(found)
    }

    /// Returns how well the best line fits.
    fn find_rows(&self, s: &Small, card: &mut Found, lines: &[String]) -> f32 {
        card.row = ROW;
        card.rows = vec![None; lines.len()];
        let Some(font) = &self.font else { return 0.0 };
        // With Alt the game shows the possible range behind each value: "+90(86-102) to Armour".
        let short: Vec<String> = lines.iter().map(|l| without_ranges(l)).collect();
        let long = place(s, card, font, lines, f32::MAX);
        let short = place(s, card, font, &short, f32::MAX);
        card.short = short.sum > long.sum;
        let best = if card.short { short } else { long };
        card.rows = best.rows;
        best.surest
    }
}

/// "+90(86-102) to Armour" → "+90 to Armour"
pub fn without_ranges(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('(') {
        let end = rest[at..].find(')').map(|e| at + e);
        let after_number = rest[..at].ends_with(|c: char| c.is_ascii_digit());
        match end {
            Some(end) if after_number && rest[at + 1..end].chars().all(|c| c.is_ascii_digit() || "-.—–".contains(c)) => out.push_str(&rest[..at]),
            Some(end) => out.push_str(&rest[..=end]),
            None => break,
        }
        rest = &rest[end.unwrap_or(at) + 1..];
    }
    out + rest
}

/// For a first look, before the exact place is known.
const PERHAPS: f32 = 0.45;
const LEFT_SURE: f32 = 0.6;
const RIGHT_SURE: f32 = 0.5;
/// Both ends together. Other things on the screen reach about 1.25, real cards 1.65 and more.
const TITLE_SURE: f32 = 1.5;
const TEXT_SURE: f32 = 0.5;

/// If there is no room above or below the item, the game puts the card beside it: so far from the mouse at most, in
/// small pixels. The widest items have two cells.
const BESIDE: usize = 80;

/// Possible title bars: the left end, and at the same height the right end, around the mouse or beside it.
fn titles(s: &Small, e: &Ends, mouse: (f32, f32)) -> Vec<Found> {
    let mouse = mouse.0.clamp(0.0, s.width as f32) as usize;
    let mut lefts: Vec<(f32, usize, usize)> = Vec::new();
    let look = e.left.middle();
    // Without its upper part, a title bar can only be at the edge.
    let lowest = if e.cut > 0 { CUT as usize / STEPS + 2 } else { s.height };
    for y in 0..s.height.saturating_sub(look.h).min(lowest) {
        for x in mouse.saturating_sub(HEIGHT)..=mouse + BESIDE {
            let l = likeness(s, look, x, y);
            if l > PERHAPS {
                lefts.push((l, x, y));
            }
        }
    }
    lefts.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Only the best place of each title bar.
    let mut apart: Vec<(f32, usize, usize)> = Vec::new();
    for l in lefts {
        if apart.len() < 16 && apart.iter().all(|a| a.1.abs_diff(l.1) > 3 || a.2.abs_diff(l.2) > 3) {
            apart.push(l);
        }
    }
    let whole = |&(_, x, y): &(f32, usize, usize)| {
        let around = |v: usize| v.saturating_sub(1)..=v + 1;
        let (l, left, top) = e.left.best(s, around(x), around(y));
        if l < LEFT_SURE {
            return None;
        }
        // The right end is at the same height.
        let (dy, y) = (top % STEPS, top / STEPS + 1);
        let row = &e.right.0[dy * STEPS..][..STEPS];
        let look = &row[STEPS / 2];
        let from = (left / STEPS + look.w).max(mouse.saturating_sub(look.w + BESIDE));
        let mut rights: Vec<(f32, usize)> = (from..s.width).map(|x| (likeness(s, look, x, y), x)).filter(|r| r.0 > PERHAPS * 0.8).collect();
        rights.sort_by(|a, b| b.0.total_cmp(&a.0));
        let exact = rights.iter().take(6).map(|&(_, x)| e.right.best(s, around(x), y.saturating_sub(1)..=y + 1));
        let (r, right, _) = exact.filter(|r| r.2.abs_diff(top) <= 2).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|r| r.0 > RIGHT_SURE)?;
        let top = top as f32 - e.cut as f32;
        if e.cut > 0 && top >= 0.0 {
            return None;
        }
        Some(Found { left: left as f32, right: right as f32 + e.width, top, head: top + e.height, title: l + r, ..Default::default() })
    };
    apart.iter().filter_map(whole).collect()
}

/// The line of text as the game draws it, one row high.
fn text_pattern(font: &FontVec, text: &str) -> Pattern {
    let per_em = font.height_unscaled() / font.units_per_em().unwrap_or(1000.0);
    let font = font.as_scaled(TEXT / PIXEL * per_em);
    let h = (ROW / PIXEL).round() as usize;
    let mut x = 1.0;
    let mut last = None;
    let mut glyphs = Vec::new();
    for c in text.chars() {
        let id = font.glyph_id(c);
        x += last.map_or(0.0, |l| font.kern(l, id));
        glyphs.push(id.with_scale_and_position(font.scale(), point(x, h as f32 * 0.8)));
        x += font.h_advance(id);
        last = Some(id);
    }
    let w = x.ceil() as usize + 1;
    let mut pixels = vec![0f32; w * h];
    for g in glyphs {
        let Some(o) = font.outline_glyph(g) else { continue };
        let at = o.px_bounds().min;
        o.draw(|gx, gy, share| {
            let (x, y) = (at.x as i32 + gx as i32, at.y as i32 + gy as i32);
            if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                let p = &mut pixels[y as usize * w + x as usize];
                *p = (*p + share * 200.0).min(200.0);
            }
        });
    }
    Pattern::new(w, h, &pixels)
}

const ROW_SURE: f32 = 0.42;
const OTHER_ORDER_SURE: f32 = 0.5;

struct Placed {
    /// How good the result is.
    sum: f32,
    /// The best single line.
    surest: f32,
    /// The middle of each row.
    rows: Vec<Option<f32>>,
}

/// Finds the lines from the title bar down to `end`, in this order as far as possible.
fn place(s: &Small, card: &Found, font: &FontVec, lines: &[String], end: f32) -> Placed {
    let middle = (card.left + card.right) / 2.0 / PIXEL;
    let first = (card.head / PIXEL) as usize;
    let count = s.height.min((end / PIXEL) as usize).saturating_sub(first + (ROW / PIXEL) as usize);
    let width = (card.right - card.left) / PIXEL;
    let scores = |text: &str| -> Vec<f32> {
        let p = text_pattern(font, text);
        let x = middle - p.w as f32 / 2.0;
        if p.w as f32 > width || x < 2.0 {
            return vec![0.0; count];
        }
        let score = |y| (0..4).map(|dx| likeness(s, &p, x as usize + dx - 1, first + y)).fold(0.0, f32::max);
        (0..count).map(score).collect()
    };
    let max = |v: &[f32]| v.iter().copied().fold(0.0, f32::max);
    let all: Vec<Vec<f32>> = lines
        .iter()
        .map(|line| {
            let whole = scores(line);
            let words: Vec<&str> = line.split(' ').collect();
            if max(&whole) >= ROW_SURE || words.len() < 5 {
                return whole;
            }
            // Perhaps on two rows: look for the first one.
            (words.len() / 2..words.len()).map(|n| scores(&words[..n].join(" "))).max_by(|a, b| max(a).total_cmp(&max(b))).unwrap_or(whole)
        })
        .collect();
    // best[i][y]: the best sum for the first i lines above y.
    let step = (ROW / PIXEL) as usize - 1;
    let mut best = vec![vec![0f32; count + 1]; lines.len() + 1];
    for i in 1..=lines.len() {
        for y in 0..=count {
            let mut v = best[i - 1][y].max(if y > 0 { best[i][y - 1] } else { 0.0 });
            if y > 0 && all[i - 1][y - 1] >= ROW_SURE {
                v = v.max(best[i - 1][(y - 1).saturating_sub(step - 1)] + all[i - 1][y - 1]);
            }
            best[i][y] = v;
        }
    }
    let mut rows = vec![None; lines.len()];
    let mut surest = 0f32;
    let mut y = count;
    let mut taken = Vec::new();
    let place_of = |row: &[f32], y: usize| {
        let exact = y as f32 + between(if y > 0 { row[y - 1] } else { 0.0 }, row[y], row.get(y + 1).copied().unwrap_or(0.0));
        Some((first as f32 + exact) * PIXEL + ROW / 2.0)
    };
    for i in (1..=lines.len()).rev() {
        while y > 0 && best[i][y] == best[i][y - 1] {
            y -= 1;
        }
        if best[i][y] == best[i - 1][y] {
            continue;
        }
        let row = &all[i - 1];
        surest = surest.max(row[y - 1]);
        rows[i - 1] = place_of(row, y - 1);
        taken.push(y - 1);
        y = (y - 1).saturating_sub(step - 1);
    }
    let mut sum = best[lines.len()][count];
    // The card can have another order than the copied text: the other lines go to free rows.
    for (row, place) in all.iter().zip(&mut rows).filter(|r| r.1.is_none()) {
        let free = (0..count).filter(|y| taken.iter().all(|t| y.abs_diff(*t) >= step));
        if let Some(y) = free.max_by(|a, b| row[*a].total_cmp(&row[*b])).filter(|y| row[*y] >= OTHER_ORDER_SURE) {
            *place = place_of(row, y);
            sum += row[y];
            taken.push(y);
        }
    }
    Placed { sum, surest, rows }
}

const BAR_SURE: f32 = 0.6;

/// The middle of each bar on the card.
fn find_bars(s: &Small, card: &Found, bar: &Shifted) -> Vec<f32> {
    let look = bar.middle();
    let x = ((card.left + card.right) / 2.0 / PIXEL - look.w as f32 / 2.0).max(1.0) as usize;
    let (first, last) = ((card.head / PIXEL).max(1.0) as usize - 1, ((card.bottom - ROW) / PIXEL) as usize);
    let scores: Vec<f32> = (first..last).map(|y| (x - 1..=x + 1).map(|x| likeness(s, look, x, y)).fold(0.0, f32::max)).collect();
    let mut bars = Vec::new();
    for (i, &v) in scores.iter().enumerate() {
        let around = &scores[i.saturating_sub(3)..(i + 4).min(scores.len())];
        if v > PERHAPS && around.iter().all(|a| *a <= v) {
            let (l, _, top) = bar.best(s, x - 1..=x + 1, (first + i).saturating_sub(1)..=first + i + 1);
            if l > BAR_SURE {
                bars.push(top as f32 + AROUND_BAR as f32 + 8.5);
            }
        }
    }
    bars
}

/// Below its lower edge the screen is not darkened any more.
fn lower_edge(s: &Small, card: &Found, from: f32) -> Option<f32> {
    let (left, right) = ((card.left / PIXEL) as usize + 1, ((card.right / PIXEL) as usize).min(s.width) - 1);
    let light = |x: usize, y: usize| (f32::from(s.pixels[y * s.width + x]) + 10.0).ln();
    let brighter = |y: usize| (left..right).filter(|&x| light(x, y + 1) - light(x, y - 1) > 0.25).count() as f32 / (right - left) as f32;
    let from = (from / PIXEL).max(1.0) as usize;
    let all: Vec<f32> = (from..s.height - 1).map(brighter).collect();
    let top = all.iter().copied().fold(0.0, f32::max);
    let first = all.iter().position(|&v| v >= 0.4 && v >= top * 0.75)?;
    // The best of the next pixels: an edge is up to three pixels wide.
    let best = (first..(first + 3).min(all.len())).max_by(|&a, &b| all[a].total_cmp(&all[b]))?;
    Some((from + best) as f32 * PIXEL + PIXEL / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that look random but are always the same.
    fn noise(seed: &mut u32) -> u8 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 24) as u8
    }

    /// A screen with a title bar of random patterns, rows of text in a Windows font, and a dark card.
    fn screen(finder: &Finder, card: (usize, usize, usize, usize), rows: &[(usize, &str)]) -> Small {
        let (width, height) = (960, HEIGHT);
        let mut seed = 7;
        let mut pixels: Vec<u8> = (0..width * height).map(|_| 60 + noise(&mut seed) / 2).collect();
        let (left, top, right, bottom) = card;
        for y in top..bottom {
            pixels[y * width + left..y * width + right].iter_mut().for_each(|p| *p /= 6);
        }
        let mut draw = |p: &Pattern, x: usize, y: usize, base: i32| {
            for (i, v) in p.pixels.iter().enumerate() {
                pixels[(y + i / p.w) * width + x + i % p.w] = (base + v).clamp(0, 255) as u8;
            }
        };
        let ends = &finder.ends[0].1;
        // Patterns begin with the second row and column.
        draw(&ends.left.0[0], left + 1, top + 1, 120);
        draw(&ends.right.0[0], right - ends.right.0[0].w, top + 1, 120);
        for (y, text) in rows {
            let p = text_pattern(finder.font.as_ref().unwrap(), text);
            let dark = -p.pixels.iter().min().unwrap();
            draw(&p, (left + right) / 2 - p.w / 2, *y, dark + 10);
        }
        Small { width, height, pixels }
    }

    fn finder() -> Finder {
        let mut seed = 1;
        let mut random = || {
            let light: Vec<u8> = (0..24 * 30).map(|_| noise(&mut seed) / 2).collect();
            let rgba = (0..96 * 120).flat_map(|i| [light[i / 96 / 4 * 24 + i % 96 / 4]; 4]).collect();
            Picture { width: 96, height: 120, rgba }
        };
        let ends = Ends::new(&Head { left: random(), middle: random(), right: random() }, 0);
        let font = std::fs::read(std::path::Path::new(&std::env::var("WINDIR").unwrap()).join("Fonts/arial.ttf")).unwrap();
        Finder { ends: vec![(Rarity::Rare, ends)], bars: Vec::new(), font: FontVec::try_from_vec(font).ok() }
    }

    const LINES: [&str; 4] = ["+90(86-102) to Armour", "Something that is not on the card", "+73(60-79) to maximum Life", "12(11-14)% increased Rarity of Items found"];

    #[test]
    fn finds_the_card_and_its_rows() {
        let f = finder();
        let lines = LINES.map(String::from);
        for short in [false, true] {
            let text = |i: usize| if short { without_ranges(LINES[i]) } else { LINES[i].to_string() };
            let s = screen(&f, (300, 100, 620, 250), &[(170, &text(0)), (181, &text(2)), (192, &text(3))]);
            let found = f.find(&s, Rarity::Rare, (460.0, 300.0), &lines, &[]).unwrap();
            assert!(found.sure(), "{found:?}");
            for (is, want) in [(found.left, 1200.0), (found.right, 2480.0), (found.top, 400.0), (found.bottom, 1000.0)] {
                assert!((is - want).abs() <= 4.0, "{found:?}");
            }
            for (row, want) in found.rows.iter().zip([Some(170.0), None, Some(181.0), Some(192.0)]) {
                assert_eq!(row.is_some(), want.is_some(), "{found:?}");
                if let (Some(row), Some(want)) = (row, want) {
                    assert!((row - want * PIXEL - ROW / 2.0).abs() <= 4.0, "{found:?}");
                }
            }
            // The card is beside the item.
            for x in [240.0, 680.0] {
                assert_eq!(f.find(&s, Rarity::Rare, (x, 300.0), &lines, &[]).as_ref(), Some(&found));
            }
            // No item of this rarity, and no card at the mouse.
            assert_eq!(f.find(&s, Rarity::Magic, (460.0, 300.0), &lines, &[]), None);
            assert_eq!(f.find(&s, Rarity::Rare, (900.0, 300.0), &lines, &[]), None);
        }
    }

    #[test]
    fn finds_a_title_bar_at_every_place_between_two_pixels() {
        // Soft shapes about 6 pixels wide with a little noise on them.
        let mut seed = 5;
        let mut fine = || {
            let rough: Vec<f32> = (0..12 * 14).map(|_| f32::from(noise(&mut seed))).collect();
            let soft = |x: usize, y: usize| {
                let (u, v) = ((x % 6) as f32 / 6.0, (y % 6) as f32 / 6.0);
                let at = |dx: usize, dy: usize| rough[(y / 6 + dy) * 12 + x / 6 + dx];
                (at(0, 0) * (1.0 - u) + at(1, 0) * u) * (1.0 - v) + (at(0, 1) * (1.0 - u) + at(1, 1) * u) * v
            };
            let light: Vec<u8> = (0..62 * 73).map(|i| (soft(i % 62, i / 62) * 0.8) as u8 + noise(&mut seed) / 6).collect();
            Picture { width: 62, height: 73, rgba: light.iter().flat_map(|l| [*l; 4]).collect() }
        };
        let head = Head { left: fine(), middle: fine(), right: fine() };
        let (e, low) = (Ends::new(&head, 0), Ends::new(&head, CUT));
        for shift in 0..STEPS * STEPS * 2 {
            // Also with 9 to 12 pixels above the edge of the screen.
            let above = if shift < STEPS * STEPS { 0 } else { 9 + shift / STEPS % STEPS };
            let e = if above > 0 { &low } else { &e };
            let (left, top) = (800 + shift % STEPS, if above > 0 { 0 } else { 400 + shift / STEPS });
            let mut big = vec![90u8; 1600 * 800];
            for (p, x0) in [(&head.left, left), (&head.right, left + 500)] {
                for (i, c) in p.rgba[above * 62 * 4..].chunks(4).enumerate() {
                    big[(top + i / 62) * 1600 + x0 + i % 62] = c[0];
                }
            }
            let mean = |i: usize| (0..16).map(|n| u32::from(big[(i / 400 * 4 + n / 4) * 1600 + i % 400 * 4 + n % 4])).sum::<u32>() / 16;
            let s = Small { width: 400, height: 200, pixels: (0..400 * 200).map(|i| mean(i) as u8).collect() };
            let found = titles(&s, e, (270.0, 0.0));
            let best = found.iter().max_by(|a, b| a.title.total_cmp(&b.title)).unwrap();
            assert!(best.title > 1.9, "{shift}: {best:?}");
            assert_eq!((best.left, best.top, best.right), (left as f32, top as f32 - above as f32, left as f32 + 562.0), "{shift}");
        }
    }

    #[test]
    fn a_frame_without_the_text_of_the_item_is_not_the_card() {
        let f = finder();
        let s = screen(&f, (300, 100, 620, 250), &[]);
        let found = f.find(&s, Rarity::Rare, (460.0, 300.0), &LINES.map(String::from), &[]).unwrap();
        assert!(found.likely() && !found.sure(), "{found:?}");
        // Without any text to compare, the frame is enough.
        assert!(f.find(&s, Rarity::Rare, (460.0, 300.0), &[], &[]).unwrap().sure());
    }

    #[test]
    fn finds_rows_in_another_order_than_in_the_text() {
        let f = finder();
        let s = screen(&f, (300, 100, 620, 250), &[(170, LINES[2]), (181, LINES[0]), (192, LINES[3])]);
        let found = f.find(&s, Rarity::Rare, (460.0, 300.0), &LINES.map(String::from), &[]).unwrap();
        for (row, want) in found.rows.iter().zip([Some(181.0), None, Some(170.0), Some(192.0)]) {
            assert_eq!(row.map(|r| ((r - ROW / 2.0) / PIXEL).round()), want, "{found:?}");
        }
    }

    #[test]
    fn finds_properties_and_bars() {
        let f = finder();
        // A bar that fades out to both sides.
        let light = |x: u32| (255 - x.abs_diff(244).min(244)) as u8;
        let line = Picture { width: 489, height: 17, rgba: (0..489 * 17).flat_map(|i| [light(i % 489), 0, 0, if (6..11).contains(&(i / 489)) { 255 } else { 0 }]).collect() };
        let bars = Shifted::new(&bar(&line));
        let f = Finder { bars: vec![(Rarity::Rare, bars)], ..f };
        let mut s = screen(&f, (300, 100, 620, 270), &[(150, "Armour: 90"), (190, LINES[0]), (201, LINES[2])]);
        for y in 178..181 {
            for x in 399..521usize {
                s.pixels[y * 960 + x] = if y == 179 { 250 - x.abs_diff(460) as u8 * 3 } else { 40 };
            }
        }
        let found = f.find(&s, Rarity::Rare, (460.0, 300.0), &LINES.map(String::from), &["Armour: 90".into(), "Spirit: 100".into()]).unwrap();
        assert!((found.properties[0].unwrap() - 150.0 * PIXEL - ROW / 2.0).abs() <= 4.0 && found.properties[1].is_none(), "{found:?}");
        assert!(found.bars.len() == 1 && (found.bars[0] - 179.5 * PIXEL).abs() <= 4.0, "{found:?}");
    }

    #[test]
    fn a_screen_without_a_card_gives_nothing() {
        let empty = Small { width: 960, height: HEIGHT, pixels: vec![0; 960 * HEIGHT] };
        assert_eq!(finder().find(&empty, Rarity::Rare, (5000.0, -3.0), &[], &[]), None);
        let tiny = Small { width: 3, height: 2, pixels: vec![9; 6] };
        assert_eq!(finder().find(&tiny, Rarity::Rare, (1.0, 1.0), &LINES.map(String::from), &[]), None);
    }

    #[test]
    fn removes_the_possible_range_only() {
        assert_eq!(without_ranges("Adds 6(5-8) to 12(10-14) Physical Damage"), "Adds 6 to 12 Physical Damage");
        assert_eq!(without_ranges("3.2(3.1-4) Life Regeneration per second"), "3.2 Life Regeneration per second");
        assert_eq!(without_ranges("-5(-10--3)% to Fire Resistance (set 2) (open"), "-5% to Fire Resistance (set 2) (open");
    }
}
