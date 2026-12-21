//! A freehand stroke made neat: the points a hand gave thinned for keeping,
//! and drawn as a smooth curve through them that keeps the corners it meant.
//!
//! The pointer comes in every few pixels, a pixel or two off the line the hand
//! meant each time. Drawn point to point, a thick stroke shows every one of
//! those kinks. Drawn smooth, a slow curve is silky; a zig-zag's sharp turns
//! are found first and kept, so it stays a zig-zag.

/// How far apart, along the stroke, the smoothed curve's points are laid before
/// smoothing (px): about the pointer's own step. Cut at the corners once after,
/// they are half as far apart.
const STEP: f32 = 4.0;
/// The reach each side of a point (px) over which its turn is measured: far
/// enough that a pixel of jitter barely turns it, near enough to find a corner.
const REACH: f32 = 10.0;
/// A turn sharper than this, over [`REACH`] each side, is a corner kept sharp:
/// the cosine of about 66°.
const CORNER_COS: f32 = 0.4;
/// How many times the laid points are eased toward their neighbours: each
/// time evens the jitter more and moves a curve 4px apart and 40 round by a
/// tenth of a pixel.
const RELAX: usize = 4;
/// The most points a stroke is laid at: a stroke far longer than the screen is
/// laid farther apart.
const MOST: f32 = 4000.0;

/// The points worth keeping of a stroke, by their place in `points`: those
/// that carry it more than `eps` px from the line through the ones kept either
/// side (Ramer–Douglas–Peucker). Its two ends always.
pub fn thin(points: &[(f32, f32)], eps: f32) -> Vec<usize> {
    let n = points.len();
    if n <= 2 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    (keep[0], keep[n - 1]) = (true, true);
    let mut todo = vec![(0, n - 1)];
    while let Some((a, b)) = todo.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (points[a], points[b]);
        let (far, at) = (a + 1..b).map(|i| (off_line(points[i], pa, pb), i)).fold((-1.0f32, a), |m, x| if x.0 > m.0 { x } else { m });
        if far > eps {
            keep[at] = true;
            todo.push((a, at));
            todo.push((at, b));
        }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

/// How far `p` is from the segment `a`–`b`.
fn off_line(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}

/// The stroke through `points` as it is drawn: its corners where it has them,
/// smooth between. Its ends are its own.
pub fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    // Points under a pixel and a half apart add only jitter.
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    let finite = |p: &&(f32, f32)| p.0.is_finite() && p.1.is_finite();
    for &p in points.iter().filter(finite) {
        if pts.last().is_none_or(|q: &(f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) >= 1.5) {
            pts.push(p);
        }
    }
    // The stroke ends where the hand stopped: its last point stands for one too near it.
    match points.iter().rev().find(finite) {
        Some(&end) if pts.last() != Some(&end) => {
            if pts.len() > 1 {
                pts.pop();
            }
            pts.push(end);
        }
        _ => {}
    }
    if pts.len() < 3 {
        return pts;
    }
    let along = lengths(&pts);
    let total = *along.last().expect("not empty");
    let step = STEP.max(total / MOST);
    let mut out = Vec::with_capacity((total / step) as usize * 2 + 8);
    let cuts = corners(&pts, &along);
    for w in cuts.windows(2) {
        let piece = resample(&pts[w[0]..=w[1]], step);
        let piece = chaikin(&(0..RELAX).fold(piece, |p, _| relax(p)));
        let skip = usize::from(!out.is_empty());
        out.extend_from_slice(&piece[skip..]);
    }
    out
}

/// How far along the stroke each point is.
fn lengths(pts: &[(f32, f32)]) -> Vec<f32> {
    let mut s = 0.0;
    let mut out = Vec::with_capacity(pts.len());
    out.push(0.0);
    for w in pts.windows(2) {
        s += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        out.push(s);
    }
    out
}

/// Where the stroke turns sharply, measured over [`REACH`] each side so that
/// jitter does not count: the sharpest point of each such turn, with the ends.
fn corners(pts: &[(f32, f32)], along: &[f32]) -> Vec<usize> {
    let n = pts.len();
    let mut cuts = vec![0];
    let mut best: Option<(usize, f32)> = None;
    let (mut back, mut fwd) = (0, 0);
    for i in 1..n - 1 {
        while back + 1 < i && along[i] - along[back + 1] >= REACH {
            back += 1;
        }
        fwd = fwd.max(i + 1);
        while fwd < n - 1 && along[fwd] - along[i] < REACH {
            fwd += 1;
        }
        // Too near an end to tell a corner from the hand settling.
        let turn = (along[i] - along[back] >= REACH * 0.5 && along[fwd] - along[i] >= REACH * 0.5).then(|| {
            let (p, a, b) = (pts[i], pts[back], pts[fwd]);
            let (u, v) = ((p.0 - a.0, p.1 - a.1), (b.0 - p.0, b.1 - p.1));
            (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1)).max(f32::EPSILON)
        });
        match (turn.filter(|&c| c < CORNER_COS), best) {
            (Some(c), Some((_, b))) if c < b => best = Some((i, c)),
            (Some(_), Some(_)) => {}
            (Some(c), None) => best = Some((i, c)),
            (None, Some((at, _))) => {
                cuts.push(at);
                best = None;
            }
            (None, None) => {}
        }
    }
    if let Some((at, _)) = best {
        cuts.push(at);
    }
    cuts.push(n - 1);
    cuts
}

/// Points every `step` px along `pts`, its two ends kept.
fn resample(pts: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let mut out = vec![pts[0]];
    let mut left = step;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let mut d = 0.0;
        while len - d >= left {
            d += left;
            let t = d / len;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            left = step;
        }
        left -= len - d;
    }
    let end = *pts.last().expect("not empty");
    let l = out[out.len() - 1];
    // The last step short of a third: its point moved to the end instead.
    if out.len() > 1 && (end.0 - l.0).hypot(end.1 - l.1) < step / 3.0 {
        out.pop();
    }
    out.push(end);
    out
}

/// Each point eased a quarter toward each neighbour: the hand's jitter
/// evened out; the ends stay.
fn relax(mut pts: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let mut prev = match pts.first() {
        Some(&p) => p,
        None => return pts,
    };
    for i in 1..pts.len().saturating_sub(1) {
        let (p, q) = (pts[i], pts[i + 1]);
        pts[i] = (0.25 * prev.0 + 0.5 * p.0 + 0.25 * q.0, 0.25 * prev.1 + 0.5 * p.1 + 0.25 * q.1);
        prev = p;
    }
    pts
}

/// Chaikin's corner cutting, once: each stretch cut at its quarters, the ends kept.
fn chaikin(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(n * 2);
    out.push(pts[0]);
    let lerp = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    for (j, w) in pts.windows(2).enumerate() {
        if j > 0 {
            out.push(lerp(w[0], w[1], 0.25));
        }
        if j + 2 < n {
            out.push(lerp(w[0], w[1], 0.75));
        }
    }
    out.push(pts[n - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far `p` is from the polyline `line`.
    fn off(line: &[(f32, f32)], p: (f32, f32)) -> f32 {
        line.windows(2).map(|w| off_line(p, w[0], w[1])).fold(f32::INFINITY, f32::min)
    }

    fn jitter(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((*seed >> 16) & 0x7fff) as f32 / 32_768.0 - 0.5
    }

    #[test]
    fn thinning_keeps_the_ends_and_the_corners() {
        // A straight run with a corner in it, a point every pixel.
        let mut pts: Vec<(f32, f32)> = (0..=50).map(|i| (i as f32, 0.0)).collect();
        pts.extend((1..=50).map(|i| (50.0, i as f32)));
        let kept = thin(&pts, 0.5);
        assert_eq!(kept, vec![0, 50, 100], "the ends and the corner, nothing between");
        // Jitter under the tolerance goes; the ends stay.
        let mut seed = 1;
        let shaky: Vec<(f32, f32)> = (0..=100).map(|i| (i as f32 * 3.0, jitter(&mut seed) * 0.8)).collect();
        let kept = thin(&shaky, 0.5);
        assert_eq!((kept[0], *kept.last().unwrap()), (0, 100));
        assert!(kept.len() < 40, "{} kept", kept.len());
        for w in kept.windows(2) {
            for i in w[0]..w[1] {
                assert!(off_line(shaky[i], shaky[w[0]], shaky[w[1]]) <= 0.5 + 1e-4, "point {i} left out of tolerance");
            }
        }
        assert_eq!(thin(&[(0.0, 0.0), (1.0, 1.0)], 0.5), vec![0, 1]);
    }

    #[test]
    fn a_zig_zag_keeps_its_corners() {
        // Legs 60px long at 4px a point, turning about 130° at each corner.
        let corners = [(0.0, 0.0), (25.0, 55.0), (50.0, 0.0), (75.0, 55.0), (100.0, 0.0)];
        let mut pts = vec![];
        for w in corners.windows(2) {
            for k in 0..15 {
                let t = k as f32 / 15.0;
                pts.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
            }
        }
        pts.push((100.0, 0.0));
        let out = smooth(&pts);
        for c in &corners {
            let near = out.iter().map(|p| (p.0 - c.0).hypot(p.1 - c.1)).fold(f32::INFINITY, f32::min);
            assert!(near < 0.01, "corner {c:?} kept sharp: nearest {near}");
        }
    }

    #[test]
    fn a_slow_curve_is_smoothed_and_stays_with_the_hand() {
        // A circle's half, 40px round, a point every 4px with the hand ±1.5px off it.
        let mut seed = 7;
        let pts: Vec<(f32, f32)> = (0..=31)
            .map(|i| {
                let a = std::f32::consts::PI * i as f32 / 31.0;
                let r = 40.0 + jitter(&mut seed) * 3.0;
                (100.0 + r * a.cos(), 100.0 + r * a.sin())
            })
            .collect();
        let out = smooth(&pts);
        assert_eq!((out[0], *out.last().unwrap()), (pts[0], *pts.last().unwrap()), "its ends are where the hand put them");
        for &p in &out {
            assert!(off(&pts, p) < 2.0, "{p:?} strays {} from the hand", off(&pts, p));
        }
        // Smoother than the hand: its distance from the circle's middle varies less.
        let spread = |line: &[(f32, f32)]| {
            let r: Vec<f32> = line.iter().map(|p| (p.0 - 100.0).hypot(p.1 - 100.0)).collect();
            r.iter().cloned().fold(f32::NEG_INFINITY, f32::max) - r.iter().cloned().fold(f32::INFINITY, f32::min)
        };
        let inner = &out[out.len() / 8..out.len() * 7 / 8];
        assert!(spread(inner) < spread(&pts) * 0.6, "{} against {}", spread(inner), spread(&pts));
        // No corner found in a curve this wide, and its turns are gentle.
        for w in out.windows(3) {
            let (u, v) = ((w[1].0 - w[0].0, w[1].1 - w[0].1), (w[2].0 - w[1].0, w[2].1 - w[1].1));
            let cos = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1));
            assert!(cos > 0.9, "a kink of {}°", cos.acos().to_degrees());
        }
    }

    #[test]
    fn a_clean_curve_is_hardly_moved() {
        let pts: Vec<(f32, f32)> = (0..=60).map(|i| (i as f32 * 4.0, 30.0 * (i as f32 / 8.0).sin())).collect();
        for p in smooth(&pts) {
            assert!(off(&pts, p) < 0.6, "{p:?} strays {}", off(&pts, p));
        }
    }

    #[test]
    fn short_and_odd_strokes_are_left_be() {
        assert!(smooth(&[]).is_empty());
        assert_eq!(smooth(&[(1.0, 2.0)]), vec![(1.0, 2.0)]);
        assert_eq!(smooth(&[(0.0, 0.0), (10.0, 0.0)]), vec![(0.0, 0.0), (10.0, 0.0)]);
        // A point not a number is passed over, not drawn to.
        let out = smooth(&[(0.0, 0.0), (f32::NAN, 1.0), (5.0, 0.0), (10.0, 0.0), (15.0, 0.0)]);
        assert!(out.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        // A stroke thousands of screens long is laid at no more than its most.
        let long: Vec<(f32, f32)> = (0..2000).map(|i| (i as f32 * 500.0, (i % 2) as f32 * 3.0)).collect();
        assert!(smooth(&long).len() < (MOST as usize) * 3);
    }
}
