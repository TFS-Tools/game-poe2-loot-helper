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
    /// Distance of two rows.
    pub row: f32,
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

    fn from_picture(p: &Picture) -> Self {
        let k = PIXEL as usize;
        let (w, h) = (p.width as usize / k, p.height as usize / k);
        let light = |x: usize, y: usize| p.rgba[(y * p.width as usize + x) * 4..][..3].iter().max().copied().unwrap_or(0) as f32;
        let mean = |i: usize| (0..k * k).map(|n| light(i % w * k + n % k, i / w * k + n / k)).sum::<f32>() / (k * k) as f32;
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

struct Ends {
    left: Pattern,
    right: Pattern,
    width: f32,
    height: f32,
}

impl Ends {
    fn new(h: &Head) -> Self {
        Ends { left: Pattern::from_picture(&h.left), right: Pattern::from_picture(&h.right), width: h.right.width as f32, height: h.left.height as f32 }
    }
}

pub struct Finder {
    ends: Vec<(Rarity, Ends)>,
    font: Option<FontVec>,
}

impl Finder {
    pub fn new(look: &Look) -> Self {
        let ends = [Rarity::Normal, Rarity::Magic, Rarity::Rare, Rarity::Unique].into_iter().flat_map(|r| {
            let f = look.frame(r);
            [(r, Ends::new(&f.double)), (r, Ends::new(&f.single))]
        });
        Finder { ends: ends.collect(), font: FontVec::try_from_vec(look.font.clone()).ok() }
    }

    /// The card of an item of this rarity that the mouse (in small pixels) points at. `lines`: the item's text.
    pub fn find(&self, s: &Small, rarity: Rarity, mouse: (f32, f32), lines: &[String]) -> Option<Found> {
        let rarity = if rarity == Rarity::Relic { Rarity::Unique } else { rarity };
        let all = self.ends.iter().filter(|(r, _)| *r == rarity).filter_map(|(_, e)| title(s, e, mouse));
        let (_, mut found) = all.max_by(|a, b| a.0.total_cmp(&b.0))?;
        self.find_rows(s, &mut found, lines);
        let last = found.rows.iter().flatten().fold(found.head + ROW, |a, b| a.max(*b));
        found.bottom = lower_edge(s, &found, last + ROW * 0.5).unwrap_or(last + ROW * 0.8);
        Some(found)
    }

    fn find_rows(&self, s: &Small, card: &mut Found, lines: &[String]) {
        card.row = ROW;
        card.rows = vec![None; lines.len()];
        let Some(font) = &self.font else { return };
        // With Alt the game shows the possible range behind each value: "+90(86-102) to Armour".
        let short: Vec<String> = lines.iter().map(|l| without_ranges(l)).collect();
        let (a, rows) = place(s, card, font, lines);
        let (b, short_rows) = place(s, card, font, &short);
        card.rows = if b > a { short_rows } else { rows };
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

const LEFT_SURE: f32 = 0.62;
const RIGHT_SURE: f32 = 0.45;

/// The title bar: its left end, and at the same height its right end, on both sides of the mouse.
fn title(s: &Small, e: &Ends, mouse: (f32, f32)) -> Option<(f32, Found)> {
    let mouse = mouse.0.clamp(0.0, s.width as f32) as usize;
    let mut best: Option<(f32, usize, usize, usize)> = None;
    let mut lefts = Vec::new();
    for y in 0..s.height.saturating_sub(e.left.h) {
        for x in mouse.saturating_sub(HEIGHT)..=mouse {
            let l = likeness(s, &e.left, x, y);
            if l > LEFT_SURE {
                lefts.push((l, x, y));
            }
        }
    }
    lefts.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(l, x, y) in lefts.iter().take(12) {
        for right in (x + e.left.w).max(mouse.saturating_sub(e.right.w))..s.width.saturating_sub(e.right.w) + 1 {
            let r = likeness(s, &e.right, right, y);
            if r > RIGHT_SURE && best.is_none_or(|b| l + r > b.0) {
                best = Some((l + r, x, y, right));
            }
        }
    }
    let (score, x, y, right) = best?;
    let at = |p: &Pattern, x: usize, dx: i32, dy: i32| match (x.checked_add_signed(dx as isize), y.checked_add_signed(dy as isize)) {
        (Some(x), Some(y)) => likeness(s, p, x, y),
        _ => 0.0,
    };
    let exact = |p: &Pattern, x: usize| x as f32 + between(at(p, x, -1, 0), at(p, x, 0, 0), at(p, x, 1, 0));
    let top = (y as f32 + between(at(&e.left, x, 0, -1), at(&e.left, x, 0, 0), at(&e.left, x, 0, 1))) * PIXEL;
    let found = Found {
        left: exact(&e.left, x) * PIXEL,
        right: exact(&e.right, right) * PIXEL + e.width,
        top,
        head: top + e.height,
        ..Default::default()
    };
    Some((score, found))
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

/// Finds the lines from top to bottom, in this order. Returns how good the result is, and the middle of each row.
fn place(s: &Small, card: &Found, font: &FontVec, lines: &[String]) -> (f32, Vec<Option<f32>>) {
    let middle = (card.left + card.right) / 2.0 / PIXEL;
    let first = (card.head / PIXEL) as usize;
    let count = s.height.saturating_sub(first + (ROW / PIXEL) as usize);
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
    let mut y = count;
    for i in (1..=lines.len()).rev() {
        while y > 0 && best[i][y] == best[i][y - 1] {
            y -= 1;
        }
        if best[i][y] == best[i - 1][y] {
            continue;
        }
        let row = &all[i - 1];
        let exact = (y - 1) as f32 + between(if y > 1 { row[y - 2] } else { 0.0 }, row[y - 1], row.get(y).copied().unwrap_or(0.0));
        rows[i - 1] = Some((first as f32 + exact) * PIXEL + ROW / 2.0);
        y = (y - 1).saturating_sub(step - 1);
    }
    (best[lines.len()][count], rows)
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
        draw(&ends.left, left, top, 120);
        draw(&ends.right, right - ends.right.w, top, 120);
        for (y, text) in rows {
            let p = text_pattern(finder.font.as_ref().unwrap(), text);
            let dark = -p.pixels.iter().min().unwrap();
            draw(&p, (left + right) / 2 - p.w / 2, *y, dark + 10);
        }
        Small { width, height, pixels }
    }

    fn finder() -> Finder {
        let mut seed = 1;
        let mut random = |w: usize, h: usize| Pattern::new(w, h, &(0..w * h).map(|_| f32::from(noise(&mut seed)) / 2.0).collect::<Vec<_>>());
        let ends = Ends { left: random(24, 30), right: random(24, 30), width: 96.0, height: 120.0 };
        let font = std::fs::read(std::path::Path::new(&std::env::var("WINDIR").unwrap()).join("Fonts/arial.ttf")).unwrap();
        Finder { ends: vec![(Rarity::Rare, ends)], font: FontVec::try_from_vec(font).ok() }
    }

    const LINES: [&str; 4] = ["+90(86-102) to Armour", "Something that is not on the card", "+73(60-79) to maximum Life", "12(11-14)% increased Rarity of Items found"];

    #[test]
    fn finds_the_card_and_its_rows() {
        let f = finder();
        let lines = LINES.map(String::from);
        for short in [false, true] {
            let text = |i: usize| if short { without_ranges(LINES[i]) } else { LINES[i].to_string() };
            let s = screen(&f, (300, 100, 620, 250), &[(170, &text(0)), (181, &text(2)), (192, &text(3))]);
            let found = f.find(&s, Rarity::Rare, (460.0, 300.0), &lines).unwrap();
            for (is, want) in [(found.left, 1200.0), (found.right, 2480.0), (found.top, 400.0), (found.bottom, 1000.0)] {
                assert!((is - want).abs() <= 4.0, "{found:?}");
            }
            for (row, want) in found.rows.iter().zip([Some(170.0), None, Some(181.0), Some(192.0)]) {
                assert_eq!(row.is_some(), want.is_some(), "{found:?}");
                if let (Some(row), Some(want)) = (row, want) {
                    assert!((row - want * PIXEL - ROW / 2.0).abs() <= 4.0, "{found:?}");
                }
            }
            // No item of this rarity, and no card at the mouse.
            assert_eq!(f.find(&s, Rarity::Magic, (460.0, 300.0), &lines), None);
            assert_eq!(f.find(&s, Rarity::Rare, (900.0, 300.0), &lines), None);
        }
    }

    #[test]
    fn a_screen_without_a_card_gives_nothing() {
        let empty = Small { width: 960, height: HEIGHT, pixels: vec![0; 960 * HEIGHT] };
        assert_eq!(finder().find(&empty, Rarity::Rare, (5000.0, -3.0), &[]), None);
        let tiny = Small { width: 3, height: 2, pixels: vec![9; 6] };
        assert_eq!(finder().find(&tiny, Rarity::Rare, (1.0, 1.0), &LINES.map(String::from)), None);
    }

    #[test]
    fn removes_the_possible_range_only() {
        assert_eq!(without_ranges("Adds 6(5-8) to 12(10-14) Physical Damage"), "Adds 6 to 12 Physical Damage");
        assert_eq!(without_ranges("3.2(3.1-4) Life Regeneration per second"), "3.2 Life Regeneration per second");
        assert_eq!(without_ranges("-5(-10--3)% to Fire Resistance (set 2) (open"), "-5% to Fire Resistance (set 2) (open");
    }
}
