//! A solid through a stack of sections: how wide and how deep it is at each
//! height, and where its middle is there.
//!
//! What a limb is. A sphere stretched into a thigh is widest in the middle and
//! comes to a point at both ends, and no amount of placing makes it taper to a
//! knee; a thigh is a list of widths.

use w3d_core::kernel::{Profile, SketchPlane, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub height: f64,
    pub width: f64,
    pub depth: f64,
    /// Where its middle is, to the right and to the back.
    pub right: f64,
    pub back: f64,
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
            width: 10.0,
            depth: 10.0,
            right: 0.0,
            back: 0.0,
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

/// How far up a rounded end its sections are, as a fraction of it. The last is
/// short of the tip: a section with no size is not a section.
const DOME: [f64; 4] = [0.45, 0.75, 0.92, 0.985];

impl Sections {
    /// One more like the last, as far above it as that is above the one before.
    pub fn grow(&mut self) {
        let step = match self.list[..] {
            [.., a, b] => b.height - a.height,
            _ => 20.0,
        };
        if let Some(&last) = self.list.last() {
            self.list.push(Section {
                height: last.height + step,
                ..last
            });
        }
    }

    /// Why this is not a solid yet.
    pub fn trouble(&self) -> Option<&'static str> {
        let sized = |s: &Section| {
            s.width > 0.0 && s.depth > 0.0 && s.width.is_finite() && s.depth.is_finite()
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
                    ..*end
                }
            })
        };
        let mut out = Vec::new();
        if let Some(first) = self.list.first().filter(|_| self.bottom > 0.0) {
            out.extend(cap(first, -self.bottom).into_iter().rev());
        }
        out.extend(&self.list);
        if let Some(last) = self.list.last().filter(|_| self.top > 0.0) {
            out.extend(cap(last, self.top));
        }
        out
    }

    fn outline(&self, s: &Section) -> Vec<(f64, f64)> {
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
}
