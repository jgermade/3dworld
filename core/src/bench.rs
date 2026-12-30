//! What the tools that make several solids at once are built on: a kernel, and
//! everything it made on the way, so that all of it can be let go of.

use crate::document::Result;
use w3d_kernel::{Body, BooleanOp, GeometryKernel, Mat4, Mesh, Tolerance, Vec3};

/// How far along a line each crossing of the solid is, nearest first.
pub(crate) fn crossings(mesh: &Mesh, from: Vec3, along: Vec3) -> Vec<f64> {
    let corner = |i: u32| {
        let [x, y, z] = mesh.positions[i as usize];
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    };
    let mut out: Vec<f64> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(corner);
            let (ab, ac) = (b - a, c - a);
            let p = along.cross(ac);
            let det = ab.dot(p);
            if det == 0.0 {
                return None;
            }
            let to = from - a;
            let u = to.dot(p) / det;
            let q = to.cross(ab);
            let v = along.dot(q) / det;
            let far = ac.dot(q) / det;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0).then_some(far)
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Turns `Z` to `along`, and puts the origin at `at`.
pub(crate) fn standing(at: Vec3, along: Vec3) -> Mat4 {
    let aside = if along.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    };
    let x = aside.cross(along).normalize(0.0).unwrap_or(Vec3::X);
    let y = along.cross(x);
    Mat4([
        [x.x, y.x, along.x, at.x],
        [x.y, y.y, along.y, at.y],
        [x.z, y.z, along.z, at.z],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

/// Which way the poles of a ball point, and a rod is turned as well. What is
/// round has a seam in it, and a seam that lies in a plane something was parted
/// at, or along another seam, comes out of a cut with a crack beside it. No way
/// is right for every part, so there are others for when one fails.
pub(crate) const ASKEW: [Vec3; 4] = [
    Vec3::new(0.43, 0.61, 0.67),
    Vec3::new(-0.58, 0.37, 0.73),
    Vec3::new(0.71, -0.53, 0.46),
    Vec3::new(0.29, 0.83, -0.48),
];

/// The kernel, and every solid made with it on the way to the two wanted.
pub(crate) struct Bench<'a, K: GeometryKernel> {
    pub kernel: &'a mut K,
    pub made: Vec<Body>,
    /// The middle of the ball, which everything is placed from.
    pub at: Vec3,
    pub askew: Vec3,
    pub tolerance: Tolerance,
}

impl<K: GeometryKernel> Bench<'_, K> {
    pub fn put(&mut self, body: Body, m: &Mat4) -> Result<Body> {
        self.made.push(body);
        let body = self.kernel.transform(body, m)?;
        self.made.push(body);
        Ok(body)
    }

    pub fn ball(&mut self, radius: f64) -> Result<Body> {
        let body = self.kernel.create_sphere(radius)?;
        let from = self.kernel.bounds(body)?.center();
        let m = standing(self.at, self.askew.normalize(0.0).unwrap_or(Vec3::Z));
        self.put(body, &m.mul(&Mat4::from_translation(from * -1.0)))
    }

    /// From `start` to `end` along `way`, both from the middle of the ball.
    pub fn rod(&mut self, radius: f64, way: Vec3, start: f64, end: f64) -> Result<Body> {
        let body = self.kernel.create_cylinder(radius, end - start)?;
        let low = self.kernel.bounds(body)?;
        let foot = Vec3::new(low.center().x, low.center().y, low.min.z);
        let turned = Mat4::from_axis_angle(Vec3::Z, 0.7, 0.0);
        let m = standing(self.at + way * start, way).mul(&turned);
        self.put(body, &m.mul(&Mat4::from_translation(foot * -1.0)))
    }

    pub fn slab(&mut self, size: Vec3, way: Vec3, along: f64) -> Result<Body> {
        let body = self.kernel.create_box(size)?;
        let from = self.kernel.bounds(body)?.center();
        let m = standing(self.at + way * along, way).mul(&Mat4::from_translation(from * -1.0));
        self.put(body, &m)
    }

    pub fn boolean(&mut self, op: BooleanOp, a: Body, b: Body) -> Result<Body> {
        let body = self.kernel.boolean(op, a, b, self.tolerance)?;
        self.made.push(body);
        Ok(body)
    }

    /// A box in axes of its own, which `m` takes to the document's.
    pub fn block(&mut self, low: Vec3, high: Vec3, m: &Mat4) -> Result<Body> {
        let body = self.kernel.create_box(high - low)?;
        let from = self.kernel.bounds(body)?.min;
        self.put(body, &m.mul(&Mat4::from_translation(low - from)))
    }

    pub fn less(&mut self, from: Body, what: Body) -> Result<Body> {
        self.boolean(BooleanOp::Difference, from, what)
    }
}

/// The place on a mesh that is nearest to `at`.
pub(crate) fn nearest(mesh: &Mesh, at: Vec3) -> Option<Vec3> {
    let corner = |i: u32| {
        let [x, y, z] = mesh.positions[i as usize];
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    };
    let on_edge = |a: Vec3, b: Vec3| {
        let along = b - a;
        let long = along.dot(along);
        let t = if long > 0.0 {
            ((at - a).dot(along) / long).clamp(0.0, 1.0)
        } else {
            0.0
        };
        a + along * t
    };
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|t| {
            let [a, b, c] = t.map(corner);
            let n = (b - a).cross(c - a);
            let flat = n.dot(n);
            // Straight down onto it, if that is inside it.
            let foot = (flat > 0.0).then(|| at - n * ((at - a).dot(n) / flat));
            let foot = foot.filter(|p| {
                [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|(u, v)| (*v - *u).cross(*p - *u).dot(n) >= 0.0)
            });
            [
                foot,
                Some(on_edge(a, b)),
                Some(on_edge(b, c)),
                Some(on_edge(c, a)),
            ]
        })
        .flatten()
        .min_by(|a, b| (*a - at).length().total_cmp(&(*b - at).length()))
}
