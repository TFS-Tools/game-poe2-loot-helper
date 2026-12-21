//! Where the item check overlay appears and when it closes by itself (screen pixels).

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The game's item popup is centred on the item; half its width, as a share of the screen height.
const POPUP_HALF: f32 = 0.27;

fn inside(v: f32, min: f32, max: f32) -> f32 {
    v.min(max).max(min)
}

/// Keeps a window of this size on the screen.
pub fn on_screen((x, y): (f32, f32), size: (f32, f32), area: Rect) -> (f32, f32) {
    (inside(x, area.x, area.x + area.w - size.0), inside(y, area.y, area.y + area.h - size.1))
}

/// Next to the item popup, towards the middle of the screen; on the other side if there is no room.
pub fn beside_item(cursor: (f32, f32), size: (f32, f32), area: Rect) -> (f32, f32) {
    let gap = (area.h * POPUP_HALF).round();
    let (left, right) = (cursor.0 - gap - size.0, cursor.0 + gap);
    let fits_left = left >= area.x;
    let fits_right = right + size.0 <= area.x + area.w;
    let prefer_left = cursor.0 > area.x + area.w / 2.0;
    let use_left = if prefer_left { fits_left || !fits_right } else { !fits_right && fits_left };
    on_screen((if use_left { left } else { right }, (cursor.1 - size.1 / 2.0).round()), size, area)
}

/// Where the two boxes go around the game's item card (any unit, y downwards).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    /// The side box is on the left of the card.
    pub left: bool,
    /// Room for its width.
    pub width: f32,
    /// The wide box is above the card.
    pub above: bool,
    /// Room for its height.
    pub height: f32,
}

/// Each box goes to the side with more room up to the edge of the screen.
pub fn around(card: Rect, area: Rect, gap: f32) -> Around {
    let (left, right) = (card.x - area.x, area.x + area.w - card.x - card.w);
    let (above, below) = (card.y - area.y, area.y + area.h - card.y - card.h);
    Around { left: left > right, width: left.max(right) - gap, above: above > below, height: above.max(below) - gap }
}

pub const ITEM_RADIUS: f32 = 70.0;
const TOLERANCE: f32 = 40.0;

fn distance(p: (f32, f32), r: Rect) -> f32 {
    let dx = (r.x - p.0).max(0.0).max(p.0 - (r.x + r.w));
    let dy = (r.y - p.1).max(0.0).max(p.1 - (r.y + r.h));
    dx.hypot(dy)
}

/// Tells when the mouse left the item – but not while it is on its way to the overlay or on it.
pub struct LeaveWatch {
    item: (f32, f32),
    nearest: f32,
    /// Screen scale: distances are for 100 %.
    scale: f32,
}

impl LeaveWatch {
    pub fn new(item: (f32, f32), scale: f32) -> Self {
        LeaveWatch { item, nearest: f32::INFINITY, scale }
    }

    pub fn left(&mut self, cursor: (f32, f32), overlay: Rect) -> bool {
        let d = distance(cursor, overlay);
        self.nearest = self.nearest.min(d).min(distance(self.item, overlay));
        let from_item = (cursor.0 - self.item.0).hypot(cursor.1 - self.item.1);
        from_item > ITEM_RADIUS * self.scale && d > self.nearest + TOLERANCE * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Rect = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1000.0 };

    #[test]
    fn appears_beside_the_popup() {
        assert_eq!(beside_item((1500.0, 500.0), (380.0, 400.0), SCREEN), (850.0, 300.0));
        assert_eq!(beside_item((300.0, 500.0), (380.0, 400.0), SCREEN), (570.0, 300.0));
        // No room towards the middle on a narrow screen: the other side.
        let narrow = Rect { w: 900.0, ..SCREEN };
        assert_eq!(beside_item((440.0, 900.0), (380.0, 400.0), narrow), (520.0, 600.0));
        // Never outside, also with an overlay taller than the screen.
        assert_eq!(beside_item((10.0, 10.0), (380.0, 1200.0), SCREEN).1, 0.0);
    }

    #[test]
    fn uses_the_sides_with_more_room() {
        // The card is at the upper right.
        let card = Rect { x: 1200.0, y: 100.0, w: 600.0, h: 300.0 };
        assert_eq!(around(card, SCREEN, 5.0), Around { left: true, width: 1195.0, above: false, height: 595.0 });
        // At the lower left.
        let card = Rect { x: 50.0, y: 650.0, w: 600.0, h: 300.0 };
        assert_eq!(around(card, SCREEN, 5.0), Around { left: false, width: 1265.0, above: true, height: 645.0 });
    }

    #[test]
    fn closes_when_the_mouse_leaves_the_item() {
        let overlay = Rect { x: 600.0, y: 300.0, w: 380.0, h: 400.0 };
        let mut w = LeaveWatch::new((300.0, 500.0), 1.0);
        assert!(!w.left((330.0, 520.0), overlay)); // still on the item
        assert!(!w.left((450.0, 500.0), overlay)); // on its way to the overlay
        assert!(!w.left((700.0, 500.0), overlay)); // on the overlay
        assert!(!w.left((590.0, 500.0), overlay)); // a little beside it
        assert!(w.left((500.0, 500.0), overlay)); // away again
        assert!(LeaveWatch::new((300.0, 500.0), 1.0).left((100.0, 500.0), overlay)); // the other way
    }
}
