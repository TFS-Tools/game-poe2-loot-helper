//! Draws egui's output into a picture in memory. The overlay uses it: a window above the game that needs no
//! graphics context of its own, and is drawn only when its content changes.
use eframe::egui::{epaint::Primitive, ClippedPrimitive, ImageData, Mesh, TextureId, TexturesDelta};
use std::collections::HashMap;

#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, Texture>,
}

struct Texture {
    size: [usize; 2],
    pixels: Vec<[f32; 4]>,
}

fn unpack(c: eframe::egui::Color32) -> [f32; 4] {
    c.to_array().map(|v| v as f32 / 255.0)
}

impl Raster {
    pub fn update(&mut self, mut delta: TexturesDelta) {
        for (id, image) in delta.set.iter().flat_map(|(id, list)| list.iter().map(move |i| (id, i))) {
            let ImageData::Color(img) = &image.image;
            let [w, h] = img.resolution();
            let pixels = img.pixels().iter().map(|c| unpack(*c));
            match (image.pos, self.textures.get_mut(id)) {
                (Some([x, y]), Some(t)) => {
                    let new: Vec<_> = pixels.collect();
                    for row in 0..h {
                        let at = (y + row) * t.size[0] + x;
                        t.pixels[at..at + w].copy_from_slice(&new[row * w..(row + 1) * w]);
                    }
                }
                _ => {
                    self.textures.insert(*id, Texture { size: [w, h], pixels: pixels.collect() });
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
        delta.clear();
    }

    /// Pixels as Windows wants them: blue, green, red, alpha, with the colours multiplied by alpha.
    /// `from`: the upper left corner of the picture.
    pub fn draw(&self, shapes: &[ClippedPrimitive], scale: f32, from: (f32, f32), width: usize, height: usize) -> Vec<u8> {
        let mut out = vec![[0f32; 4]; width * height];
        for ClippedPrimitive { clip_rect, primitive } in shapes {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let Some(texture) = self.textures.get(&mesh.texture_id) else { continue };
            let clip = [
                (clip_rect.min.x * scale - from.0).round().max(0.0) as usize,
                (clip_rect.min.y * scale - from.1).round().max(0.0) as usize,
                ((clip_rect.max.x * scale - from.0).round().max(0.0) as usize).min(width),
                ((clip_rect.max.y * scale - from.1).round().max(0.0) as usize).min(height),
            ];
            for t in mesh.indices.as_chunks::<3>().0 {
                triangle(mesh, [t[0], t[1], t[2]].map(|i| i as usize), texture, scale, from, clip, &mut out, width);
            }
        }
        out.iter().flat_map(|p| [p[2], p[1], p[0], p[3]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect()
    }
}

#[allow(clippy::too_many_arguments)]
/// Fills the pixels whose centre is inside. Edges belong to one of two neighbours only, so no pixel is drawn twice.
fn triangle(mesh: &Mesh, index: [usize; 3], tex: &Texture, scale: f32, from: (f32, f32), clip: [usize; 4], out: &mut [[f32; 4]], width: usize) {
    let mut v = index.map(|i| &mesh.vertices[i]);
    let p = |i: usize, v: &[&eframe::egui::epaint::Vertex; 3]| (v[i].pos.x * scale - from.0, v[i].pos.y * scale - from.1);
    let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let mut area = edge(p(0, &v), p(1, &v), p(2, &v).0, p(2, &v).1);
    if area < 0.0 {
        v.swap(1, 2);
        area = -area;
    }
    if area <= 1e-6 {
        return;
    }
    let (a, b, c) = (p(0, &v), p(1, &v), p(2, &v));
    let x0 = (a.0.min(b.0).min(c.0).floor().max(0.0) as usize).max(clip[0]);
    let y0 = (a.1.min(b.1).min(c.1).floor().max(0.0) as usize).max(clip[1]);
    let x1 = (a.0.max(b.0).max(c.0).ceil().max(0.0) as usize).min(clip[2]);
    let y1 = (a.1.max(b.1).max(c.1).ceil().max(0.0) as usize).min(clip[3]);
    let owns = |a: (f32, f32), b: (f32, f32)| (a.1 == b.1 && b.0 > a.0) || b.1 < a.1;
    let own = [owns(b, c), owns(c, a), owns(a, b)];
    let colors = v.map(|v| unpack(v.color));
    let same_color = colors[0] == colors[1] && colors[1] == colors[2];
    let same_uv = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
    let flat = same_uv.then(|| sample(tex, v[0].uv.x, v[0].uv.y));
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w = [edge(b, c, px, py), edge(c, a, px, py), edge(a, b, px, py)];
            if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !own[i])) {
                continue;
            }
            let w = w.map(|v| v / area);
            let color = if same_color { colors[0] } else { std::array::from_fn(|k| (0..3).map(|i| colors[i][k] * w[i]).sum()) };
            let texel = flat.unwrap_or_else(|| sample(tex, (0..3).map(|i| v[i].uv.x * w[i]).sum(), (0..3).map(|i| v[i].uv.y * w[i]).sum()));
            let dst = &mut out[y * width + x];
            let alpha = color[3] * texel[3];
            for k in 0..4 {
                dst[k] = color[k] * texel[k] + dst[k] * (1.0 - alpha);
            }
        }
    }
}

/// Smooth reading between four texture pixels.
fn sample(t: &Texture, u: f32, v: f32) -> [f32; 4] {
    let [w, h] = t.size;
    let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let at = |x: f32, y: f32| t.pixels[(y.max(0.0) as usize).min(h - 1) * w + (x.max(0.0) as usize).min(w - 1)];
    let (x, y) = (x.floor(), y.floor());
    let [a, b, c, d] = [at(x, y), at(x + 1.0, y), at(x, y + 1.0), at(x + 1.0, y + 1.0)];
    std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
}
