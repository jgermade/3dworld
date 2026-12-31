//! A line drawn on a solid and cut into it: the edge of a panel, the parting
//! between two fingers.

use crate::bench::{ASKEW, Bench, crossings};
use crate::document::{Document, NodeId, Result};
use w3d_kernel::{GeometryKernel, KernelError, Profile, SketchPlane, Vec3};

/// A place on the surface, and which way it faces there.
pub type OnSurface = (Vec3, Vec3);

/// As many places as a line is cut through, however many it was drawn with.
const MOST: usize = 14;

/// Evenly along what was drawn, with the shake of the hand taken out.
pub fn steadied(drawn: &[OnSurface], width: f64) -> Vec<OnSurface> {
    let mut gone = vec![0.0];
    for w in drawn.windows(2) {
        gone.push(gone[gone.len() - 1] + (w[1].0 - w[0].0).length());
    }
    let long = gone[gone.len() - 1];
    if drawn.len() < 2 || long < width * 2.0 {
        return Vec::new();
    }
    let n = ((long / (width * 3.0)).ceil() as usize).clamp(3, MOST);
    let step = long / (n - 1) as f64;
    let at = |far: f64| {
        let i = gone.partition_point(|g| *g < far).clamp(1, drawn.len() - 1);
        let (a, b) = (drawn[i - 1], drawn[i]);
        let part = gone[i] - gone[i - 1];
        let t = if part > 0.0 {
            ((far - gone[i - 1]) / part).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    // Each is the middle of what was drawn about it, and the ends stay put.
    let about = |i: usize| {
        if i == 0 || i == n - 1 {
            return at(step * i as f64);
        }
        let near: [_; 17] =
            core::array::from_fn(|k| at(step * (i as f64 + (k as f64 - 8.0) / 17.0)));
        let sum = near
            .iter()
            .fold((Vec3::ZERO, Vec3::ZERO), |s, p| (s.0 + p.0, s.1 + p.1));
        (sum.0 * (1.0 / 17.0), sum.1 * (1.0 / 17.0))
    };
    (0..n).map(about).collect()
}

impl<K: GeometryKernel> Document<K> {
    /// Cuts lines into a solid, each through places on its surface. One never
    /// goes further than half way through what is there.
    pub fn engrave(
        &mut self,
        id: NodeId,
        lines: &[Vec<OnSurface>],
        width: f64,
        deep: f64,
    ) -> Result<()> {
        let whole = self.node(id)?.body;
        let mesh = self.mesh(id)?;
        let mut walls: Vec<f64> = lines
            .iter()
            .flatten()
            .filter_map(|(at, facing)| {
                let through = crossings(mesh, *at + *facing * width, *facing * -1.0);
                // One that meets an edge of the mesh is in both its triangles.
                let gaps = through.windows(2).map(|w| w[1] - w[0]);
                gaps.into_iter().find(|w| *w > width * 0.01)
            })
            .collect();
        walls.sort_by(f64::total_cmp);
        // Not the least of them: where a joint is opened the wall comes to
        // nothing, and a line that runs up to there is still a line.
        let wall = walls.get(walls.len() / 4).copied();
        let deep = wall.map_or(deep, |w| deep.min(w / 2.0));
        let tolerance = self.tolerance();
        let mut bench = Bench {
            kernel: self.kernel_mut(),
            made: Vec::new(),
            at: Vec3::ZERO,
            askew: ASKEW[0],
            tolerance,
        };
        let mut cut = Ok(whole);
        for line in lines {
            cut = cut.and_then(|body| {
                let groove = groove(line, width, deep)
                    .ok_or(KernelError::Degenerate("that line is too short to cut"))?;
                let groove = bench.kernel.loft(&groove.0, &groove.1)?;
                bench.made.push(groove);
                bench.less(body, groove)
            });
        }
        for body in bench.made {
            self.track(body);
        }
        let cut = cut?;
        // A kernel can lose a cut and say nothing: it is looked for.
        let quality = self.quality();
        let after = self.kernel().tessellate(cut, quality)?;
        // Not at the ends, which are the edge of it.
        let places = || lines.iter().flat_map(|l| &l[1..l.len() - 1]);
        let sunk = places().filter(|(at, facing)| {
            let through = crossings(&after, *at + *facing * width, *facing * -1.0);
            through.first().is_none_or(|far| *far > width + deep / 2.0)
        });
        if sunk.count() * 2 < places().count() {
            return Err(KernelError::Failed("the line was not cut".into()).into());
        }
        self.begin_transaction("Line");
        self.remake(id, "Line", cut);
        self.commit_transaction();
        Ok(())
    }
}

/// An oval as wide as the line and as deep, half of it under the surface.
fn groove(line: &[OnSurface], width: f64, deep: f64) -> Option<(Vec<Profile>, Vec<SketchPlane>)> {
    if line.len() < 3 {
        return None;
    }
    let vertices: Vec<_> = (0..8)
        .map(|i| {
            let (sin, cos) = (f64::from(i) * core::f64::consts::FRAC_PI_4).sin_cos();
            (cos * width / 2.0, sin * deep)
        })
        .collect();
    let mut planes = Vec::new();
    for (i, (at, facing)) in line.iter().enumerate() {
        let (before, after) = (
            line[i.saturating_sub(1)].0,
            line[(i + 1).min(line.len() - 1)].0,
        );
        let along = (after - before).normalize(0.0)?;
        let side = along.cross(*facing).normalize(0.0)?;
        planes.push(SketchPlane {
            origin: *at,
            x_axis: side,
            y_axis: side.cross(along),
        });
    }
    let profile = Profile::Smooth { vertices };
    Some((vec![profile; planes.len()], planes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shaky_line_is_steadied_and_ends_where_it_was_ended() {
        let drawn: Vec<_> = (0..=100)
            .map(|i| {
                let shake = if i % 2 == 0 { 0.2 } else { -0.2 };
                (Vec3::new(f64::from(i) * 0.2, shake, 0.0), Vec3::Z)
            })
            .collect();
        let line = steadied(&drawn, 0.5);
        assert!(line.len() <= MOST);
        assert_eq!(line[0], drawn[0]);
        assert!((line[line.len() - 1].0 - drawn[100].0).length() < 1.0e-9);
        let inner = &line[1..line.len() - 1];
        assert!(inner.iter().all(|(p, _)| p.y.abs() < 0.1), "{inner:?}");
        assert!(steadied(&drawn[..3], 0.5).is_empty());
        assert!(steadied(&[], 0.5).is_empty());
    }
}
