//! A solid through a stack of sections: how wide and how deep it is at each
//! height, and where its middle is there.
//!
//! What a limb is. A sphere stretched into a thigh is widest in the middle and
//! comes to a point at both ends, and no amount of placing makes it taper to a
//! knee; a thigh is a list of widths.

use w3d_kernel::{Mat4, Profile, SketchPlane, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub height: f64,
    pub width: f64,
    pub depth: f64,
    /// Where its middle is, to the right and to the back.
    pub right: f64,
    pub back: f64,
    /// How far each point of the outline has been pulled away from the middle,
    /// or pushed towards it. Empty until somebody does.
    pub pulled: Vec<f64>,
}

impl Default for Section {
    fn default() -> Self {
        Self {
            height: 0.0,
            width: 10.0,
            depth: 10.0,
            right: 0.0,
            back: 0.0,
            pulled: Vec::new(),
        }
    }
}

/// What a solid was made from, kept beside it so that it can be shaped again:
/// the sections, and where the solid has been taken since.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub sections: Sections,
    pub place: Mat4,
}

impl Shape {
    /// This shape after its solid was moved by `m`.
    #[must_use]
    pub fn moved(self, m: &Mat4) -> Self {
        Self {
            place: m.mul(&self.place),
            sections: self.sections,
        }
    }

    /// From the document into the shape's own axes; `None` for one that was
    /// flattened, which has no way back.
    pub fn inwards(&self) -> Option<Mat4> {
        let m = &self.place;
        let column = |v| m.transform_vector(v);
        let (x, y, z) = (column(Vec3::X), column(Vec3::Y), column(Vec3::Z));
        let volume = x.dot(y.cross(z));
        if volume == 0.0 || !volume.is_finite() {
            return None;
        }
        let rows = [y.cross(z), z.cross(x), x.cross(y)].map(|r| r * (1.0 / volume));
        let from = m.transform_point(Vec3::ZERO);
        let [a, b, c] = rows.map(|r| [r.x, r.y, r.z, -r.dot(from)]);
        Some(Mat4([a, b, c, [0.0, 0.0, 0.0, 1.0]]))
    }
}

/// One touch of the brush, in the shape's own axes.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub at: Vec3,
    /// The way it pulls, and how far at the middle of the brush.
    pub by: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sections {
    pub list: Vec<Section>,
    /// 0 is an ellipse, 100 nearly a rectangle.
    pub square: f64,
    /// Flat sides with cut corners instead of a smooth outline.
    pub faceted: bool,
    /// How far a rounded end stands out below the first section and above the
    /// last; 0 leaves the end flat.
    pub bottom: f64,
    pub top: f64,
}

impl Default for Sections {
    fn default() -> Self {
        let at = |height| Section {
            height,
            ..Section::default()
        };
        Self {
            list: vec![at(0.0), at(20.0)],
            square: 0.0,
            faceted: false,
            bottom: 0.0,
            top: 0.0,
        }
    }
}

/// Points round a smooth outline. A multiple of four, so that the widest and
/// the deepest points are among them and the size asked for is the size made.
const ROUND: usize = 16;

/// How near its middle a point can be pushed, as a part of where it was drawn.
const LEAST: f64 = 0.15;

/// More sections than this and the solid takes longer to make than a person
/// waits after letting go.
const MOST: usize = 40;

/// How far up a rounded end its sections are, as a fraction of it. The last is
/// short of the tip: a section with no size is not a section.
const DOME: [f64; 4] = [0.45, 0.75, 0.92, 0.985];

impl Sections {
    /// One more like the last, as far above it as that is above the one before.
    pub fn grow(&mut self) {
        let step = match &self.list[..] {
            [.., a, b] => b.height - a.height,
            _ => 20.0,
        };
        if let Some(mut last) = self.list.last().cloned() {
            last.height += step;
            self.list.push(last);
        }
    }

    /// Why this is not a solid yet.
    pub fn trouble(&self) -> Option<&'static str> {
        let sized = |s: &Section| {
            s.width > 0.0
                && s.depth > 0.0
                && [s.height, s.width, s.depth, s.right, s.back]
                    .iter()
                    .chain(&s.pulled)
                    .all(|v| v.is_finite())
        };
        if self.list.len() < 2 {
            Some("a solid needs two sections")
        } else if !self.list.iter().all(sized) {
            Some("every section needs a width and a depth")
        } else if self.list.windows(2).any(|w| w[1].height <= w[0].height) {
            Some("each section has to be higher than the one before")
        } else {
            None
        }
    }

    /// The sections with the rounded ends among them, from the bottom up.
    fn all(&self) -> Vec<Section> {
        let cap = |end: &Section, stands: f64| {
            DOME.map(|t| {
                let shrink = (1.0 - t * t).sqrt();
                Section {
                    height: end.height + stands * t,
                    width: end.width * shrink,
                    depth: end.depth * shrink,
                    pulled: end.pulled.iter().map(|p| p * shrink).collect(),
                    ..*end
                }
            })
        };
        let mut out = Vec::new();
        if let Some(first) = self.list.first().filter(|_| self.bottom > 0.0) {
            out.extend(cap(first, -self.bottom).into_iter().rev());
        }
        out.extend(self.list.iter().cloned());
        if let Some(last) = self.list.last().filter(|_| self.top > 0.0) {
            out.extend(cap(last, self.top));
        }
        out
    }

    fn outline(&self, s: &Section) -> Vec<(f64, f64)> {
        let mut points = self.drawn(s);
        // Pulled for another kind of outline: these are not its points.
        if s.pulled.len() == points.len() {
            for (p, by) in points.iter_mut().zip(&s.pulled) {
                let out = p.0.hypot(p.1);
                // Always outwards from the middle, so an outline cannot cross
                // itself however it is pulled about.
                let scale = ((out + by) / out).max(LEAST);
                *p = (p.0 * scale, p.1 * scale);
            }
        }
        points
    }

    /// The outline as the numbers have it, before anybody pulled at it.
    fn drawn(&self, s: &Section) -> Vec<(f64, f64)> {
        let (a, b) = (s.width / 2.0, s.depth / 2.0);
        let square = (self.square / 100.0).clamp(0.0, 1.0);
        if self.faceted {
            let cut = a.min(b) * (0.6 - 0.45 * square);
            return vec![
                (a, cut - b),
                (a, b - cut),
                (a - cut, b),
                (cut - a, b),
                (-a, b - cut),
                (-a, cut - b),
                (cut - a, -b),
                (a - cut, -b),
            ];
        }
        // A superellipse: 2 is an ellipse, and the corners fill out from there.
        let power = 2.0 / (2.0 + 6.0 * square * square);
        (0..ROUND)
            .map(|i| {
                // Exact on the axes, where `cos` is not quite zero.
                let quarter = ROUND / 4;
                let (sin, cos) = match (i / quarter, i % quarter) {
                    (0, 0) => (0.0, 1.0),
                    (1, 0) => (1.0, 0.0),
                    (2, 0) => (0.0, -1.0),
                    (3, 0) => (-1.0, 0.0),
                    _ => (i as f64 / ROUND as f64 * core::f64::consts::TAU).sin_cos(),
                };
                let out = |v: f64| {
                    if v == 0.0 {
                        0.0
                    } else {
                        v.signum() * v.abs().powf(power)
                    }
                };
                (a * out(cos), b * out(sin))
            })
            .collect()
    }

    /// What the kernel lofts.
    pub fn profiles(&self) -> (Vec<Profile>, Vec<SketchPlane>) {
        self.all()
            .iter()
            .map(|s| {
                let vertices = self.outline(s);
                let profile = if self.faceted {
                    Profile::Polygon { vertices }
                } else {
                    Profile::Smooth { vertices }
                };
                let plane = SketchPlane {
                    origin: Vec3::new(s.right, s.back, s.height),
                    ..SketchPlane::default()
                };
                (profile, plane)
            })
            .unzip()
    }

    /// A ball to push and pull at.
    #[must_use]
    pub fn clay() -> Self {
        let list = [-9.9, -9.3, -8.0, -5.0, 0.0, 5.0, 8.0, 9.3, 9.9]
            .map(|height: f64| {
                let across = 2.0 * (100.0 - height * height).sqrt();
                Section {
                    height,
                    width: across,
                    depth: across,
                    ..Section::default()
                }
            })
            .to_vec();
        Self {
            list,
            square: 0.0,
            faceted: false,
            bottom: 0.0,
            top: 0.0,
        }
    }

    /// Puts sections in where they are further apart than `gap`, about
    /// `height`: a brush can only move what is there.
    fn refine(&mut self, height: f64, reach: f64, gap: f64) {
        let mut i = 0;
        while i + 1 < self.list.len() && self.list.len() < MOST {
            let (a, b) = (self.list[i].height, self.list[i + 1].height);
            if b - a > gap && b > height - reach && a < height + reach {
                let between = self.between(i);
                self.list.insert(i + 1, between);
            } else {
                i += 1;
            }
        }
    }

    /// A section half way from one to the next, on the curve through the four
    /// about it rather than on the straight line, which would dent the solid.
    fn between(&self, i: usize) -> Section {
        let (a, b) = (&self.list[i], &self.list[i + 1]);
        let before = i.checked_sub(1).map(|i| &self.list[i]);
        let after = self.list.get(i + 2);
        let height = (a.height + b.height) / 2.0;
        let step = b.height - a.height;
        let value = |of: &dyn Fn(&Section) -> f64| {
            let (y0, y1) = (of(a), of(b));
            let rise = (y1 - y0) / step;
            // The kernel's rule: level where it turns, or it would bulge.
            let slope = |s: Option<&Section>, end: &Section| {
                s.map_or(rise, |s| {
                    let other = (of(s) - of(end)) / (s.height - end.height);
                    if other * rise > 0.0 {
                        2.0 * other * rise / (other + rise)
                    } else {
                        0.0
                    }
                })
            };
            let mid = (y0 + y1) / 2.0 + step * (slope(before, a) - slope(after, b)) / 8.0;
            mid.clamp(y0.min(y1), y0.max(y1))
        };
        let points = self.points();
        let pulled = if a.pulled.is_empty() && b.pulled.is_empty() {
            Vec::new()
        } else {
            (0..points)
                .map(|k| value(&|s| s.pulled.get(k).copied().unwrap_or(0.0)))
                .collect()
        };
        Section {
            height,
            width: value(&|s| s.width),
            depth: value(&|s| s.depth),
            right: value(&|s| s.right),
            back: value(&|s| s.back),
            pulled,
        }
    }

    fn points(&self) -> usize {
        if self.faceted { 8 } else { ROUND }
    }

    /// The brush needs a point of the outline and a section inside it, or it
    /// moves nothing.
    fn reach(&self, size: f64) -> f64 {
        let widest = self
            .list
            .iter()
            .map(|s| s.width.max(s.depth))
            .fold(0.0, f64::max);
        size.max(widest * core::f64::consts::PI / self.points() as f64 * 0.75)
    }

    /// Makes sure there is something under the brush to move.
    pub fn ready(&mut self, at: Vec3, size: f64) {
        let reach = self.reach(size);
        self.refine(at.z, reach, reach * 0.6);
        let points = self.points();
        for s in &mut self.list {
            if s.pulled.len() != points {
                s.pulled = vec![0.0; points];
            }
        }
    }

    /// How much of the brush each point of each section feels.
    fn felt(&self, at: Vec3, size: f64) -> Vec<Vec<f64>> {
        let reach = self.reach(size);
        self.list
            .iter()
            .map(|s| {
                self.outline(s)
                    .into_iter()
                    .map(|(x, y)| {
                        let p = Vec3::new(s.right + x, s.back + y, s.height);
                        let t = (p - at).length() / reach;
                        if t < 1.0 { (1.0 - t * t).powi(2) } else { 0.0 }
                    })
                    .collect()
            })
            .collect()
    }

    /// Pulls the surface about each touch. Where two of them meet, as at the
    /// middle of a symmetrical shape, the pull is shared and not added.
    pub fn pull(&mut self, touches: &[Touch], size: f64) {
        let felt: Vec<_> = touches.iter().map(|t| self.felt(t.at, size)).collect();
        for i in 0..self.list.len() {
            let drawn = self.drawn(&self.list[i]);
            let s = &mut self.list[i];
            if s.pulled.len() != drawn.len() {
                continue;
            }
            for (k, (x, y)) in drawn.into_iter().enumerate() {
                let out = x.hypot(y);
                let all: f64 = felt.iter().map(|f| f[i][k]).sum();
                let by: f64 = touches
                    .iter()
                    .zip(&felt)
                    .map(|(t, f)| f[i][k] * (t.by.x * x + t.by.y * y) / out)
                    .sum();
                s.pulled[k] = (s.pulled[k] + by / all.max(1.0)).max(out * (LEAST - 1.0));
            }
        }
    }

    /// Takes the surface about each place towards what surrounds it.
    pub fn smooth(&mut self, places: &[Vec3], size: f64, strength: f64) {
        for &at in places {
            let felt = self.felt(at, size);
            // Where the points are now, from the middle of the shape there.
            let out: Vec<Vec<f64>> = self
                .list
                .iter()
                .map(|s| self.outline(s).iter().map(|p| p.0.hypot(p.1)).collect())
                .collect();
            for i in 0..self.list.len() {
                let points = out[i].len();
                if self.list[i].pulled.len() != points {
                    continue;
                }
                for k in 0..points {
                    let mut near =
                        vec![out[i][(k + 1) % points], out[i][(k + points - 1) % points]];
                    if i > 0 && i + 1 < out.len() {
                        // By height, as sections are not evenly apart.
                        let (a, b) = (&self.list[i - 1], &self.list[i + 1]);
                        let t = (self.list[i].height - a.height) / (b.height - a.height);
                        let level = out[i - 1][k] * (1.0 - t) + out[i + 1][k] * t;
                        near.extend([level, level]);
                    }
                    let mean = near.iter().sum::<f64>() / near.len() as f64;
                    self.list[i].pulled[k] += (mean - out[i][k]) * felt[i][k] * strength;
                }
            }
        }
    }

    /// The surface as a net of points, each row a closed ring, from the bottom
    /// up: what is drawn, and what the pointer meets, while it is being shaped.
    /// Near enough to the solid to work on, and quick enough to redraw as the
    /// pointer moves.
    pub fn net(&self) -> Vec<Vec<Vec3>> {
        const ROUND_IN: usize = 4;
        const UP_IN: usize = 3;
        let rings: Vec<Vec<Vec3>> = self
            .all()
            .iter()
            .map(|s| {
                let points = self.outline(s);
                let n = points.len();
                let place = |(x, y): (f64, f64)| Vec3::new(s.right + x, s.back + y, s.height);
                if self.faceted {
                    // Each corner twice, so that its two sides are flat.
                    return points
                        .iter()
                        .enumerate()
                        .flat_map(|(k, &p)| [place(p), place(points[(k + 1) % n])])
                        .collect();
                }
                (0..n * ROUND_IN)
                    .map(|j| {
                        let t = (j % ROUND_IN) as f64 / ROUND_IN as f64;
                        let p = |by: usize| place(points[(j / ROUND_IN + n + by - 1) % n]);
                        curve(p(0), p(1), p(2), p(3), t)
                    })
                    .collect()
            })
            .collect();
        let last = rings.len().saturating_sub(1);
        let mut net = Vec::new();
        for i in 0..last {
            for step in 0..UP_IN {
                let t = step as f64 / UP_IN as f64;
                net.push(
                    (0..rings[i].len())
                        .map(|k| {
                            let (a, b) = (rings[i][k], rings[i + 1][k]);
                            if step == 0 {
                                return a;
                            }
                            let ease = |of: fn(Vec3) -> f64| {
                                let slope = |low: Vec3, mid: Vec3, high: Vec3| {
                                    let (r, s) = (
                                        (of(mid) - of(low)) / (mid.z - low.z),
                                        (of(high) - of(mid)) / (high.z - mid.z),
                                    );
                                    if r * s > 0.0 {
                                        2.0 * r * s / (r + s)
                                    } else {
                                        0.0
                                    }
                                };
                                let h = b.z - a.z;
                                let rise = (of(b) - of(a)) / h;
                                let m0 = if i > 0 {
                                    slope(rings[i - 1][k], a, b)
                                } else {
                                    rise
                                };
                                let m1 = if i + 1 < last {
                                    slope(a, b, rings[i + 2][k])
                                } else {
                                    rise
                                };
                                let (t2, t3) = (t * t, t * t * t);
                                of(a) * (2.0 * t3 - 3.0 * t2 + 1.0)
                                    + h * m0 * (t3 - 2.0 * t2 + t)
                                    + of(b) * (3.0 * t2 - 2.0 * t3)
                                    + h * m1 * (t3 - t2)
                            };
                            Vec3::new(ease(|v| v.x), ease(|v| v.y), a.z + (b.z - a.z) * t)
                        })
                        .collect(),
                );
            }
        }
        net.extend(rings.into_iter().next_back());
        net
    }

    /// The outlines and the lines up the sides, to draw while it is being made.
    pub fn wires(&self) -> Vec<Vec<Vec3>> {
        let mut rings: Vec<Vec<Vec3>> = self
            .all()
            .iter()
            .map(|s| {
                let mut ring: Vec<_> = self
                    .outline(s)
                    .into_iter()
                    .map(|(x, y)| Vec3::new(s.right + x, s.back + y, s.height))
                    .collect();
                ring.extend(ring.first().copied());
                ring
            })
            .collect();
        let around = rings.first().map_or(0, |r| r.len() - 1);
        let sides: Vec<Vec<Vec3>> = (0..around)
            .step_by(around / 4 + usize::from(around == 0))
            .map(|i| rings.iter().map(|ring| ring[i]).collect())
            .collect();
        rings.extend(sides);
        rings
    }
}

/// Through `b` and `c`, leaning as `a` and `d` have it (Catmull and Rom).
fn curve(a: Vec3, b: Vec3, c: Vec3, d: Vec3, t: f64) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    (b * 2.0
        + (c - a) * t
        + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2
        + (b * 3.0 - a - c * 3.0 + d) * t3)
        * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_as_wide_and_as_deep_as_it_says_whatever_its_corners() {
        for (faceted, square) in [(false, 0.0), (false, 70.0), (false, 100.0), (true, 50.0)] {
            let made = Sections {
                square,
                faceted,
                ..Sections::default()
            };
            let s = Section {
                height: 0.0,
                width: 12.0,
                depth: 7.0,
                right: 0.0,
                back: 0.0,
                ..Section::default()
            };
            let points = made.outline(&s);
            let most = |f: fn(&(f64, f64)) -> f64| points.iter().map(f).fold(f64::MIN, f64::max);
            assert_eq!((most(|p| p.0), most(|p| p.1)), (6.0, 3.5));
            assert_eq!((most(|p| -p.0), most(|p| -p.1)), (6.0, 3.5));
            assert!(Profile::Polygon { vertices: points }.validate().is_ok());
        }
    }

    #[test]
    fn rounded_ends_stand_outside_the_sections_and_stay_in_order() {
        let mut made = Sections {
            bottom: 4.0,
            top: 3.0,
            ..Sections::default()
        };
        let all = made.all();
        assert!(all.windows(2).all(|w| w[0].height < w[1].height));
        assert!(all[0].height > -4.0 && all[0].height < -3.9);
        assert!(all[all.len() - 1].height < 23.0);
        assert_eq!(made.trouble(), None);

        made.grow();
        assert_eq!(made.list[2].height, 40.0);
        made.list[1].height = 50.0;
        assert!(made.trouble().is_some());
    }

    fn width_at(made: &Sections, height: f64) -> (f64, f64) {
        let ring = made
            .net()
            .into_iter()
            .min_by(|a, b| (a[0].z - height).abs().total_cmp(&(b[0].z - height).abs()))
            .unwrap();
        ring.iter()
            .fold((0.0, 0.0), |(l, r), p| (l.min(p.x), r.max(p.x)))
    }

    #[test]
    fn the_brush_pulls_where_it_is_and_nowhere_else() {
        let mut made = Sections::clay();
        let at = Vec3::new(10.0, 0.0, 0.0);
        made.ready(at, 4.0);
        assert!(made.list.len() > 9, "{}", made.list.len());
        made.pull(
            &[Touch {
                at,
                by: Vec3::new(3.0, 0.0, 0.0),
            }],
            4.0,
        );
        let (left, right) = width_at(&made, 0.0);
        assert!((right - 13.0).abs() < 0.2, "{right}");
        assert!((left + 10.0).abs() < 0.05, "{left}");
        let far = width_at(&made, 9.3).1;
        assert!((far - 3.68).abs() < 0.2, "{far}");
        assert_eq!(made.trouble(), None);
    }

    #[test]
    fn a_shape_pulled_on_both_sides_stays_the_same_on_both() {
        let mut made = Sections::clay();
        for y in [-9.0, -3.0, 0.0] {
            let x = (100.0f64 - y * y).sqrt();
            let touch = |side: f64| Touch {
                at: Vec3::new(side * x, y, 1.0),
                by: Vec3::new(side * 0.8, y / 10.0, 0.0),
            };
            made.ready(Vec3::new(x, y, 1.0), 5.0);
            made.pull(&[touch(1.0), touch(-1.0)], 5.0);
        }
        for ring in made.net() {
            let (l, r) = ring
                .iter()
                .fold((0.0f64, 0.0f64), |(l, r), p| (l.min(p.x), r.max(p.x)));
            assert!((l + r).abs() < 1.0e-9, "{l} {r}");
        }
    }

    /// How far out the surface is straight to the right, half way up.
    fn straight_out(made: &Sections) -> f64 {
        let ring = made
            .net()
            .into_iter()
            .min_by(|a, b| a[0].z.abs().total_cmp(&b[0].z.abs()))
            .unwrap();
        ring[0].x
    }

    #[test]
    fn pushed_past_its_middle_it_stops_short_and_smoothing_brings_it_back() {
        let mut made = Sections::clay();
        let at = Vec3::new(10.0, 0.0, 0.0);
        made.ready(at, 4.0);
        for _ in 0..20 {
            made.pull(
                &[Touch {
                    at,
                    by: Vec3::new(-50.0, 0.0, 0.0),
                }],
                4.0,
            );
        }
        let dent = straight_out(&made);
        assert!(dent > 0.0, "{dent}");
        for _ in 0..200 {
            made.smooth(&[at], 14.0, 0.5);
        }
        let mended = straight_out(&made);
        assert!(mended > 6.0 && mended > dent, "{mended}");
    }

    #[test]
    fn putting_a_section_in_leaves_the_solid_where_it_was() {
        let mut made = Sections::clay();
        let before = made.net();
        made.ready(Vec3::ZERO, 3.0);
        for ring in before {
            let (_, now) = width_at(&made, ring[0].z);
            let was = ring.iter().fold(0.0, |r: f64, p| r.max(p.x));
            assert!((now - was).abs() < 0.45, "{was} {now} at {}", ring[0].z);
        }
    }

    #[test]
    fn a_shape_that_was_moved_knows_the_way_back() {
        let shape = Box::new(Shape {
            sections: Sections::clay(),
            place: Mat4::IDENTITY,
        });
        let m = Mat4::from_translation(Vec3::new(3.0, -4.0, 5.0))
            .mul(&Mat4::from_axis_angle(
                Vec3::new(1.0, 2.0, 3.0),
                0.7,
                1.0e-12,
            ))
            .mul(&Mat4::from_scale(Vec3::new(-2.0, 1.0, 0.5)));
        let shape = shape.moved(&m);
        let p = Vec3::new(1.0, 2.0, 3.0);
        let there = shape.place.transform_point(p);
        assert!((shape.inwards().unwrap().transform_point(there) - p).length() < 1.0e-9);
        let flat = shape.moved(&Mat4::from_scale(Vec3::new(1.0, 1.0, 0.0)));
        assert!(flat.inwards().is_none());
    }
}
