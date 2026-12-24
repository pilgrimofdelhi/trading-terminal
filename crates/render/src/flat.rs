//! A frame's triangles gathered into as few shapes as a 2D canvas can be asked for.
//!
//! Most triangles come two at a time, the halves of a rectangle or of a line's
//! stretch ([`Frame::rect`](crate::Frame::rect), [`Frame::line`](crate::Frame::line)). A canvas is told of each corner in a call
//! of its own, and those calls were nearly all a flat chart cost: such a pair goes as one shape.

pub type Pt = (f32, f32);

/// What a canvas is asked to fill. Its outline always turns the same way, whichever
/// way its triangles did: a run of them is filled as one path by the nonzero rule,
/// where two that overlap turning opposite ways cancel out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Upright: left, top, width and height.
    Rect(f32, f32, f32, f32),
    Quad([Pt; 4]),
    Triangle([Pt; 3]),
}

fn turn(a: Pt, b: Pt, c: Pt) -> f64 {
    let (ax, ay) = (f64::from(a.0), f64::from(a.1));
    (f64::from(b.0) - ax) * (f64::from(c.1) - ay) - (f64::from(b.1) - ay) * (f64::from(c.0) - ax)
}

/// The shape that starts at a triangle's first vertex, and how many vertices it takes: six
/// where the triangle after it is its other half, in its colour, else three. `positions` and
/// `colors` run from that vertex to the end of the batch, as a [`Frame`](crate::Frame) holds
/// them; none where less than a triangle is left.
pub fn shape(positions: &[f32], colors: &[u8]) -> Option<(Shape, usize)> {
    let at = |i: usize| (positions[i * 2], positions[i * 2 + 1]);
    if positions.len() < 6 {
        return None;
    }
    let (a, b, c) = (at(0), at(1), at(2));
    let first = turn(a, b, c);
    // The halves as `rect` and `line` lay them, a b c and b d c: their common side is b c.
    if positions.len() >= 12 && colors.len() >= 16 && colors[..4] == colors[12..16] && at(3) == b && at(5) == c {
        let d = at(4);
        let second = turn(b, d, c);
        // Either side of that side: on the same one they lie over each other, and are no quad.
        if first > 0.0 && second > 0.0 || first < 0.0 && second < 0.0 {
            // Every corner checked: a slanted or sheared one is never taken for an upright one.
            if a.1 == b.1 && a.0 == c.0 && d == (b.0, c.1) && b.0 > a.0 && c.1 > a.1 {
                return Some((Shape::Rect(a.0, a.1, b.0 - a.0, c.1 - a.1), 6));
            }
            return Some((Shape::Quad(if first > 0.0 { [a, b, d, c] } else { [a, c, d, b] }), 6));
        }
    }
    Some((Shape::Triangle(if first < 0.0 { [a, c, b] } else { [a, b, c] }), 3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Frame};

    fn shapes(f: &Frame) -> Vec<Shape> {
        let (mut v, mut out) = (0, Vec::new());
        while let Some((s, n)) = shape(&f.positions[v * 2..], &f.colors[v * 4..]) {
            out.push(s);
            v += n;
        }
        assert_eq!(v, f.vertex_count(), "every vertex taken, once");
        out
    }

    fn frame() -> Frame {
        let mut f = Frame::default();
        f.begin(1000.0, 1000.0, 2.0, Color::hex(0));
        f
    }

    fn corners(s: &Shape) -> Vec<Pt> {
        match *s {
            Shape::Rect(x, y, w, h) => vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
            Shape::Quad(p) => p.to_vec(),
            Shape::Triangle(p) => p.to_vec(),
        }
    }

    /// How many times an outline goes round a point.
    fn winding(outline: &[Pt], p: Pt) -> i32 {
        (0..outline.len())
            .map(|i| {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                if a.1 <= p.1 && b.1 > p.1 && turn(a, b, p) > 0.0 {
                    1
                } else if a.1 > p.1 && b.1 <= p.1 && turn(a, b, p) < 0.0 {
                    -1
                } else {
                    0
                }
            })
            .sum()
    }

    fn random() -> impl FnMut() -> f32 {
        let mut s = 0x9e37_79b9_7f4a_7c15_u64;
        move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    #[test]
    fn a_rectangle_is_one_shape_and_a_slanted_line_never_an_upright_one() {
        let ink = Color::hex(0x336699);
        let mut f = frame();
        f.rect(10.0, 20.0, 30.0, 40.0, ink);
        f.line(0.0, 0.0, 100.0, 50.0, 2.0, ink);
        // All but upright: a thousandth of a pixel off it.
        f.line(0.0, 10.0, 100.0, 10.001, 2.0, ink);
        // Sheared: its top and foot level, its sides not.
        f.triangle((0.0, 0.0), (10.0, 0.0), (3.0, 10.0), ink);
        f.triangle((10.0, 0.0), (13.0, 10.0), (3.0, 10.0), ink);
        let s = shapes(&f);
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], Shape::Rect(10.0, 20.0, 30.0, 40.0));
        assert!(s[1..].iter().all(|s| matches!(s, Shape::Quad(_))), "{s:?}");
    }

    #[test]
    fn triangles_that_are_no_halves_stay_apart() {
        let (ink, other) = (Color::hex(0x336699), Color::hex(0x336698));
        let mut f = frame();
        // Two colours.
        f.triangle((0.0, 0.0), (10.0, 0.0), (0.0, 10.0), ink);
        f.triangle((10.0, 0.0), (10.0, 10.0), (0.0, 10.0), other);
        // One side in common, but over each other rather than side by side.
        f.triangle((0.0, 0.0), (10.0, 0.0), (0.0, 10.0), ink);
        f.triangle((10.0, 0.0), (1.0, 1.0), (0.0, 10.0), ink);
        // The second without area.
        f.triangle((0.0, 0.0), (10.0, 0.0), (0.0, 10.0), ink);
        f.triangle((10.0, 0.0), (5.0, 5.0), (0.0, 10.0), ink);
        assert_eq!(shapes(&f).len(), 6);
        assert!(shape(&[0.0; 4], &[0; 8]).is_none());
    }

    /// Whatever two triangles come, the shapes cover the points they covered, as many times, all turning one way.
    #[test]
    fn a_shape_covers_what_its_triangles_did() {
        let mut r = random();
        let (mut quads, mut rects, mut apart) = (0, 0, 0);
        for k in 0..20_000 {
            let mut f = frame();
            let mut p = || (r() * 100.0, r() * 100.0);
            let (a, b, c, d) = (p(), p(), p(), p());
            let (b, c, d) = if k % 4 == 0 { ((b.0, a.1), (a.0, c.1), (b.0, c.1)) } else { (b, c, d) };
            f.triangle(a, b, c, Color::hex(0xffffff));
            f.triangle(b, d, c, Color::hex(0xffffff));
            let got = shapes(&f);
            match got[0] {
                Shape::Rect(..) => rects += 1,
                Shape::Quad(_) => quads += 1,
                Shape::Triangle(_) => apart += 1,
            }
            let one_way = |t: [Pt; 3]| if turn(t[0], t[1], t[2]) < 0.0 { [t[0], t[2], t[1]] } else { t };
            let (t0, t1) = (one_way([a, b, c]), one_way([b, d, c]));
            for _ in 0..20 {
                let q = p();
                let was = winding(&t0, q) + winding(&t1, q);
                let now: i32 = got.iter().map(|s| winding(&corners(s), q)).sum();
                // On an edge to within a rounding, either answer is right.
                let near = [(a, b), (b, c), (c, a), (b, d), (d, c)].iter().any(|(m, n)| crate::geometry::distance_to_segment(q, *m, *n) < 1e-3);
                assert!(was == now || near, "{a:?} {b:?} {c:?} {d:?} at {q:?}: {was} then, {now} now");
            }
        }
        assert!(quads > 1000 && rects > 1000 && apart > 1000, "{quads} {rects} {apart}");
    }
}
