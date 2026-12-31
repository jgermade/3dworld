//! A model that something is made like: triangles to look at, cut through and
//! measure against, and never part of what is made.

use std::collections::{HashMap, HashSet};

use w3d_kernel::{Aabb, Mat4, Mesh, SketchPlane, Vec3};

/// One closed line, in the two directions of the plane it lies on.
pub type Loop = Vec<(f64, f64)>;

/// One connected piece of the model.
#[derive(Clone, Debug, Default)]
pub struct Piece {
    pub name: String,
    pub points: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    tree: Tree,
}

#[derive(Clone, Debug, Default)]
struct Tree {
    boxes: Vec<(Aabb, Inside)>,
    order: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
enum Inside {
    /// The box after this one, and that one.
    Two(usize),
    These(usize, usize),
}

impl Tree {
    fn of(all: &[[Vec3; 3]]) -> Self {
        let mut tree = Self {
            boxes: Vec::new(),
            order: (0..u32::try_from(all.len()).unwrap_or(0)).collect(),
        };
        if !all.is_empty() {
            let mut order = core::mem::take(&mut tree.order);
            tree.split(all, &mut order, 0);
            tree.order = order;
        }
        tree
    }

    fn split(&mut self, all: &[[Vec3; 3]], order: &mut [u32], first: usize) {
        let mut around = Aabb::EMPTY;
        for corner in order.iter().flat_map(|&t| all[t as usize]) {
            around.expand(corner);
        }
        let here = self.boxes.len();
        self.boxes
            .push((around, Inside::These(first, first + order.len())));
        if order.len() <= 8 {
            return;
        }
        let size = around.size();
        let axis = (0..3)
            .max_by(|&a, &b| size.axis(a).total_cmp(&size.axis(b)))
            .unwrap_or(0);
        let along = |t: &u32| all[*t as usize].iter().map(|p| p.axis(axis)).sum::<f64>();
        let half = order.len() / 2;
        order.select_nth_unstable_by(half, |a, b| along(a).total_cmp(&along(b)));
        let (low, high) = order.split_at_mut(half);
        self.split(all, low, first);
        let second = self.boxes.len();
        self.split(all, high, first + half);
        self.boxes[here].1 = Inside::Two(second);
    }
}

/// How far a point is from a box, squared.
fn away(b: &Aabb, p: Vec3) -> f64 {
    let gap = |i| (b.min.axis(i) - p.axis(i)).max(p.axis(i) - b.max.axis(i));
    (0..3).map(|i| gap(i).max(0.0).powi(2)).sum()
}

/// The point of a triangle that is nearest (Ericson, *Real-Time Collision
/// Detection*, 5.1.5).
pub(crate) fn nearest_on([a, b, c]: [Vec3; 3], p: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let all = 1.0 / (va + vb + vc);
    a + ab * (vb * all) + ac * (vc * all)
}

/// How far along a line from a point goes through a triangle, if it does.
fn crossed([a, b, c]: [Vec3; 3], from: Vec3, way: Vec3) -> Option<f64> {
    let side = |p: Vec3, q: Vec3| way.dot((p - from).cross(q - from)) >= 0.0;
    let all = [side(a, b), side(b, c), side(c, a)];
    if all[0] != all[1] || all[1] != all[2] {
        return None;
    }
    let facing = (b - a).cross(c - a);
    let far = (a - from).dot(facing) / way.dot(facing);
    (far > 0.0).then_some(far)
}

impl Piece {
    pub fn new(name: impl Into<String>, points: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Self {
        let corners = |t: &[u32; 3]| t.map(|i| points[i as usize]);
        let all: Vec<_> = triangles.iter().map(corners).collect();
        Self {
            name: name.into(),
            tree: Tree::of(&all),
            points,
            triangles,
        }
    }

    /// What a solid looks like, to be measured against.
    pub fn of_mesh(mesh: &Mesh) -> Self {
        let point = |p: &[f32; 3]| Vec3::new(p[0].into(), p[1].into(), p[2].into());
        let points = mesh.positions.iter().map(point).collect();
        let triangles = mesh.indices.as_chunks::<3>().0.to_vec();
        Self::new("", points, triangles)
    }

    /// The parts that are not joined to each other.
    pub fn split(self) -> Vec<Self> {
        let mut up: Vec<u32> = (0..u32::try_from(self.points.len()).unwrap_or(0)).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        for [a, b, c] in &self.triangles {
            for (p, q) in [(*a, *b), (*a, *c)] {
                let (p, q) = (top(&mut up, p), top(&mut up, q));
                up[p.max(q) as usize] = p.min(q);
            }
        }
        let mut which: HashMap<u32, usize> = HashMap::new();
        let mut parts: Vec<(Vec<Vec3>, Vec<[u32; 3]>)> = Vec::new();
        let mut now = vec![u32::MAX; self.points.len()];
        for t in &self.triangles {
            let n = *which.entry(top(&mut up, t[0])).or_insert_with(|| {
                parts.push(<_>::default());
                parts.len() - 1
            });
            let (points, triangles) = &mut parts[n];
            triangles.push(t.map(|i| {
                let new = &mut now[i as usize];
                if *new == u32::MAX {
                    *new = u32::try_from(points.len()).unwrap_or(0);
                    points.push(self.points[i as usize]);
                }
                *new
            }));
        }
        parts
            .into_iter()
            .map(|(points, triangles)| Self::new(self.name.clone(), points, triangles))
            .collect()
    }

    pub fn shifted(self, by: Vec3) -> Self {
        let points = self.points.iter().map(|p| *p + by).collect();
        Self::new(self.name, points, self.triangles)
    }

    #[must_use]
    pub fn moved(self, m: &Mat4) -> Self {
        let points = self.points.iter().map(|p| m.transform_point(*p)).collect();
        Self::new(self.name, points, self.triangles)
    }

    pub fn corners(&self, triangle: usize) -> [Vec3; 3] {
        self.triangles[triangle].map(|i| self.points[i as usize])
    }

    pub fn bounds(&self) -> Aabb {
        self.tree.boxes.first().map_or(Aabb::EMPTY, |b| b.0)
    }

    pub fn volume(&self) -> f64 {
        let six = |i| {
            let [a, b, c] = self.corners(i);
            a.dot(b.cross(c))
        };
        (0..self.triangles.len()).map(six).sum::<f64>() / 6.0
    }

    /// Whether a point is in it, and further than that from its surface.
    pub fn holds(&self, p: Vec3, deep: f64) -> bool {
        // A direction that is along nothing that anybody draws.
        let way = Vec3::new(0.5377, 0.2718, 0.7982);
        let mut through = 0;
        self.along(p, way, f64::INFINITY, |_| {
            through += 1;
            f64::INFINITY
        });
        through % 2 == 1 && !self.is_near(p, deep)
    }

    /// How far it is from a point to the surface that way, if it is no further
    /// than that: `way` being one long.
    pub fn hit(&self, from: Vec3, way: Vec3, within: f64) -> Option<f64> {
        let mut near = None;
        self.along(from, way, within, |far| {
            let best = near.map_or(far, |n: f64| n.min(far));
            near = Some(best);
            best
        });
        near
    }

    /// Every triangle that way, until as far as each of them says.
    fn along(&self, p: Vec3, way: Vec3, within: f64, mut met: impl FnMut(f64) -> f64) {
        let mut within = within;
        let mut left = vec![0];
        while let Some(i) = left.pop() {
            let Some((around, inside)) = self.tree.boxes.get(i) else {
                continue;
            };
            let (mut from, mut to) = (0.0, within);
            for axis in 0..3 {
                if way.axis(axis) == 0.0 {
                    if p.axis(axis) < around.min.axis(axis) || p.axis(axis) > around.max.axis(axis)
                    {
                        to = -1.0;
                    }
                    continue;
                }
                let at = |v: Vec3| (v.axis(axis) - p.axis(axis)) / way.axis(axis);
                let (a, b) = (at(around.min), at(around.max));
                from = f64::max(from, a.min(b));
                to = f64::min(to, a.max(b));
            }
            if from > to {
                continue;
            }
            match *inside {
                Inside::Two(second) => left.extend([second, i + 1]),
                Inside::These(a, b) => {
                    for &t in &self.tree.order[a..b] {
                        let far = crossed(self.corners(t as usize), p, way);
                        if let Some(far) = far.filter(|f| *f <= within) {
                            within = met(far);
                        }
                    }
                }
            }
        }
    }

    /// Whether any of it is so near a point, which is quicker to say than where.
    pub fn is_near(&self, p: Vec3, near: f64) -> bool {
        let near = near * near;
        let mut left = vec![0];
        while let Some(i) = left.pop() {
            let Some((around, inside)) = self.tree.boxes.get(i) else {
                continue;
            };
            if away(around, p) > near {
                continue;
            }
            match *inside {
                Inside::Two(second) => left.extend([second, i + 1]),
                Inside::These(from, to) => {
                    for &t in &self.tree.order[from..to] {
                        let d = nearest_on(self.corners(t as usize), p) - p;
                        if d.dot(d) <= near {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// The point of its surface that is nearest.
    pub fn nearest(&self, p: Vec3) -> Option<Vec3> {
        let mut best = (f64::INFINITY, None);
        let mut left = vec![0];
        while let Some(at) = left.pop() {
            let Some((around, inside)) = self.tree.boxes.get(at) else {
                break;
            };
            if away(around, p) >= best.0 {
                continue;
            }
            match *inside {
                Inside::Two(second) => {
                    let first = at + 1;
                    let far = |i: usize| away(&self.tree.boxes[i].0, p);
                    // The nearer one is looked at first.
                    if far(first) < far(second) {
                        left.extend([second, first]);
                    } else {
                        left.extend([first, second]);
                    }
                }
                Inside::These(from, to) => {
                    for &t in &self.tree.order[from..to] {
                        let on = nearest_on(self.corners(t as usize), p);
                        let far = (on - p).dot(on - p);
                        if far < best.0 {
                            best = (far, Some(on));
                        }
                    }
                }
            }
        }
        best.1
    }

    /// The closed lines where a plane goes through it. What is solid is to the
    /// left of each, seen from where the plane faces.
    pub fn section(&self, plane: &SketchPlane) -> Vec<Loop> {
        let normal = plane.x_axis.cross(plane.y_axis);
        let height: Vec<f64> = self
            .points
            .iter()
            .map(|p| (*p - plane.origin).dot(normal))
            .collect();
        let above = |i: u32| height[i as usize] >= 0.0;
        // From the edge a line comes in by to the one it goes out by. An edge is
        // the same one for both of its triangles, so nothing has to be near.
        let mut next: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        let mut starts = Vec::new();
        for t in &self.triangles {
            let mut ends = [None, None];
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if above(a) != above(b) {
                    ends[usize::from(above(b))] = Some((a.min(b), a.max(b)));
                }
            }
            if let [Some(down), Some(up)] = ends {
                next.insert(down, up);
                starts.push(down);
            }
        }
        let point = |(a, b): (u32, u32)| {
            let (ha, hb) = (height[a as usize], height[b as usize]);
            let (pa, pb) = (self.points[a as usize], self.points[b as usize]);
            let p = pa + (pb - pa) * (ha / (ha - hb)) - plane.origin;
            (p.dot(plane.x_axis), p.dot(plane.y_axis))
        };
        let mut all = Vec::new();
        for start in starts {
            let mut line = Vec::new();
            let mut at = start;
            while let Some(to) = next.remove(&at) {
                let p = point(at);
                if line.last() != Some(&p) {
                    line.push(p);
                }
                at = to;
            }
            if at == start && line.len() > 2 {
                all.push(line);
            }
        }
        all
    }
}

/// Two facets that turn from one another by less than this are one surface to
/// the eye: the cosine of 30 degrees.
const ONE_SURFACE: f64 = 0.866;

impl Piece {
    /// To be drawn: smooth where it is round, and with a line along its edges.
    pub fn shown(&self) -> Mesh {
        let facing: Vec<Vec3> = (0..self.triangles.len())
            .map(|i| {
                let [a, b, c] = self.corners(i);
                (b - a).cross(c - a)
            })
            .collect();
        let one = |a: Vec3, b: Vec3| a.dot(b) >= ONE_SURFACE * a.length() * b.length();
        let mut round: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        let mut sides: HashMap<(u32, u32), u32> = HashMap::new();
        let mut mesh = Mesh::default();
        let small = |p: Vec3| [p.x as f32, p.y as f32, p.z as f32];
        for (i, t) in (0u32..).zip(&self.triangles) {
            for k in 0..3 {
                round[t[k] as usize].push(i);
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let Some(over) = sides.insert((a.min(b), a.max(b)), i) else {
                    continue;
                };
                if !one(facing[over as usize], facing[i as usize]) {
                    let n = mesh.line_positions.len() as u32;
                    mesh.line_indices.extend([n, n + 1]);
                    let ends = [a, b].map(|p| small(self.points[p as usize]));
                    mesh.line_positions.extend(ends);
                }
            }
        }
        for (i, t) in self.triangles.iter().enumerate() {
            for p in t {
                let near = round[*p as usize].iter().map(|j| facing[*j as usize]);
                let sum = near
                    .filter(|f| one(*f, facing[i]))
                    .fold(Vec3::ZERO, |a, b| a + b);
                mesh.indices.push(mesh.positions.len() as u32);
                mesh.positions.push(small(self.points[*p as usize]));
                mesh.normals
                    .push(small(sum.normalize(0.0).unwrap_or(Vec3::Z)));
            }
            mesh.face_of_triangle.push(0);
        }
        mesh
    }
}

/// Fewer flat faces than this are a shape somebody drew, however many sides it has.
const MANY: usize = 400;

/// To be drawn, what a solid of flat faces is. One with very many, of a triangle
/// or two each, is a round one said in them, as a copy is: it shades as that, and
/// has lines only where it turns sharply.
pub fn eased(mesh: Mesh) -> Mesh {
    let faces: HashSet<u32> = mesh.face_of_triangle.iter().copied().collect();
    if faces.len() < MANY || mesh.triangle_count() > faces.len() * 4 {
        return mesh;
    }
    let key = |p: &[f32; 3]| p.map(|v| (v + 0.0).to_bits());
    let mut ids: HashMap<[u32; 3], u32> = HashMap::new();
    let mut points = Vec::new();
    let mut id = |p: &[f32; 3]| {
        *ids.entry(key(p)).or_insert_with(|| {
            points.push(Vec3::new(p[0].into(), p[1].into(), p[2].into()));
            points.len() as u32 - 1
        })
    };
    let own: Vec<u32> = mesh.positions.iter().map(&mut id).collect();
    let ends: Vec<u32> = mesh.line_positions.iter().map(&mut id).collect();
    let each = mesh.indices.as_chunks::<3>().0;
    let triangles = each.iter().map(|t| t.map(|i| own[i as usize])).collect();
    let mut shown = Piece::new("", points, triangles).shown();
    let mut sharp: HashSet<[[u32; 3]; 2]> = HashSet::new();
    for l in shown.line_positions.as_chunks::<2>().0 {
        let [a, b] = [key(&l[0]), key(&l[1])];
        sharp.extend([[a, b], [b, a]]);
    }
    shown.line_positions.clear();
    shown.line_indices.clear();
    shown.face_of_triangle = mesh.face_of_triangle;
    for (i, l) in mesh.line_indices.as_chunks::<2>().0.iter().enumerate() {
        let at = l.map(|i| mesh.line_positions[i as usize]);
        if ends[l[0] as usize] == ends[l[1] as usize] || !sharp.contains(&at.map(|p| key(&p))) {
            continue;
        }
        let n = shown.line_positions.len() as u32;
        shown.line_indices.extend([n, n + 1]);
        shown.line_positions.extend(at);
        shown.edge_of_line.extend(mesh.edge_of_line.get(i));
    }
    shown
}

/// How far off is still as good as the last, in millimetres. Printers with a
/// 0.4 nozzle are right to about 0.1.
pub const BANDS: [f64; 4] = [0.02, 0.05, 0.1, 0.25];

/// A surface in as many parts as there are bands, and one more: each has what is
/// that far from `there`.
pub fn banded(mesh: &Mesh, there: &Piece) -> Vec<Mesh> {
    let mut bands = vec![Mesh::default(); BANDS.len() + 1];
    let point = |p: [f32; 3]| Vec3::new(p[0].into(), p[1].into(), p[2].into());
    let off = |p: Vec3| there.nearest(p).map_or(f64::INFINITY, |q| (q - p).length());
    let each: Vec<f64> = mesh.positions.iter().map(|p| off(point(*p))).collect();
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| point(mesh.positions[i as usize]));
        let far = t.map(|i| each[i as usize]).into_iter().fold(0.0, f64::max);
        let far = far.max(off((a + b + c) * (1.0 / 3.0)));
        let band = BANDS.iter().filter(|b| far > **b).count();
        let band = &mut bands[band];
        for i in t.map(|i| i as usize) {
            band.indices.push(band.positions.len() as u32);
            band.positions.push(mesh.positions[i]);
            band.normals.push(mesh.normals[i]);
        }
        band.face_of_triangle.push(0);
    }
    bands
}

/// How far one surface is from another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apart {
    pub mean: f64,
    /// Nineteen parts in twenty are nearer than this.
    pub most: f64,
    pub worst: f64,
    /// Where that is.
    pub at: Vec3,
}

/// How far `these` are from `there`, each counting for as much area as it has.
pub fn apart(these: &Piece, there: &Piece) -> Option<Apart> {
    let mut all = Vec::with_capacity(these.triangles.len());
    let step = there.bounds().size().length() / 60.0;
    for i in 0..these.triangles.len() {
        let [a, b, c] = these.corners(i);
        let area = (b - a).cross(c - a).length() / 2.0;
        // In as many as it is large: a flat side can be two triangles.
        let sides = [b - a, c - b, a - c].map(Vec3::length);
        let long = sides.into_iter().fold(0.0, f64::max);
        let n = (long / step).ceil().clamp(1.0, 64.0) as u32;
        let each = f64::from(n);
        for (u, v, up) in (0..n).flat_map(|u| {
            let row = (0..n - u).map(move |v| (u, v, true));
            row.chain((1..n - u).map(move |v| (u, v, false)))
        }) {
            let part = if up { 1.0 / 3.0 } else { -1.0 / 3.0 };
            let (u, v) = (f64::from(u), f64::from(v));
            // The ones that point down lie between those that point up.
            let (u, v) = if up { (u, v) } else { (u + 1.0, v) };
            let p = a + (b - a) * ((u + part) / each) + (c - a) * ((v + part) / each);
            all.push(((there.nearest(p)? - p).length(), area / (each * each), p));
        }
        // A corner has no area of its own, and is where the worst is.
        for p in [a, b, c] {
            all.push(((there.nearest(p)? - p).length(), 0.0, p));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let whole: f64 = all.iter().map(|a| a.1).sum();
    let mut gone = 0.0;
    let most = all.iter().find(|a| {
        gone += a.1;
        gone >= whole * 0.95
    });
    let last = all.last()?;
    Some(Apart {
        mean: all.iter().map(|a| a.0 * a.1).sum::<f64>() / whole,
        most: most.map_or(last.0, |a| a.0),
        worst: last.0,
        at: last.2,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from the origin.
    fn block(size: Vec3) -> Piece {
        let points = (0..8)
            .map(|i| {
                let on = |bit: u32, v: f64| if i & bit > 0 { v } else { 0.0 };
                Vec3::new(on(1, size.x), on(2, size.y), on(4, size.z))
            })
            .collect();
        let sides = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles = sides
            .iter()
            .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
            .collect();
        Piece::new("block", points, triangles)
    }

    #[test]
    fn a_box_is_shown_with_flat_sides_and_its_twelve_edges() {
        let shown = block(Vec3::new(4.0, 6.0, 8.0)).shown();
        assert_eq!(shown.indices.len(), 36);
        assert_eq!(shown.line_indices.len(), 24);
        for n in &shown.normals {
            assert!(n.iter().any(|v| v.abs() > 0.999), "{n:?}");
        }
    }

    #[test]
    fn what_is_off_is_in_the_band_that_says_so() {
        let b = block(Vec3::new(4.0, 6.0, 8.0));
        let higher = block(Vec3::new(4.0, 6.0, 8.07));
        let bands = banded(&higher.shown(), &b);
        // The top, and the sides, whose upper corners are above it.
        let many: Vec<usize> = bands.iter().map(|m| m.indices.len() / 3).collect();
        assert_eq!(many, [2, 0, 10, 0, 0]);
    }

    #[test]
    fn a_plane_through_a_box_is_its_side_with_the_solid_on_the_left() {
        let b = block(Vec3::new(4.0, 6.0, 8.0));
        assert!((b.volume() - 192.0).abs() < 1.0e-9);
        // Through its corners as well as between them.
        for z in [3.0, 8.0] {
            let plane = SketchPlane {
                origin: Vec3::new(0.0, 0.0, z),
                ..SketchPlane::default()
            };
            let all = b.section(&plane);
            assert_eq!(all.len(), 1, "at {z}");
            let mut twice = 0.0;
            for i in 0..all[0].len() {
                let ((x0, y0), (x1, y1)) = (all[0][i], all[0][(i + 1) % all[0].len()]);
                twice += x0 * y1 - x1 * y0;
            }
            assert!((twice / 2.0 - 24.0).abs() < 1.0e-9, "{twice} at {z}");
        }
    }

    #[test]
    fn what_is_not_joined_is_another_piece() {
        let (a, b) = (
            block(Vec3::new(1.0, 1.0, 1.0)),
            block(Vec3::new(2.0, 2.0, 2.0)),
        );
        let b = b.shifted(Vec3::new(10.0, 0.0, 0.0));
        let more = u32::try_from(a.points.len()).unwrap();
        let points = [a.points, b.points].concat();
        let far = b.triangles.iter().map(|t| t.map(|i| i + more));
        let triangles = a.triangles.iter().copied().chain(far).collect();
        let parts = Piece::new("two", points, triangles).split();
        let volumes: Vec<_> = parts.iter().map(|p| p.volume().round()).collect();
        assert_eq!(volumes, [1.0, 8.0]);
    }

    #[test]
    fn a_larger_box_is_as_far_as_it_is_larger() {
        let (a, b) = (
            block(Vec3::new(10.0, 10.0, 10.0)),
            block(Vec3::new(10.0, 10.0, 10.5)),
        );
        let far = apart(&b, &a).unwrap();
        assert!((far.worst - 0.5).abs() < 1.0e-9, "{far:?}");
        assert!((far.at.z - 10.5).abs() < 1.0e-9);
        let same = apart(&a, &a).unwrap();
        assert!(same.worst < 1.0e-12);
        let on = a.nearest(Vec3::new(12.0, 5.0, 5.0)).unwrap();
        assert!((on - Vec3::new(10.0, 5.0, 5.0)).length() < 1.0e-12);
    }

    /// A drum of that many sides, two triangles each and none on its ends, said as
    /// a kernel says it: a face and its own corners for each triangle.
    fn drum(sides: u32) -> Mesh {
        let mut mesh = Mesh::default();
        let at = |i: u32, z: f32| {
            let turn = f64::from(i % sides) / f64::from(sides) * core::f64::consts::TAU;
            [turn.cos() as f32, turn.sin() as f32, z]
        };
        for i in 0..sides {
            let [a, b, c, d] = [at(i, 0.0), at(i + 1, 0.0), at(i + 1, 1.0), at(i, 1.0)];
            for t in [[a, b, c], [a, c, d]] {
                for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let n = mesh.line_positions.len() as u32;
                    mesh.edge_of_line.push(n / 2);
                    mesh.line_indices.extend([n, n + 1]);
                    mesh.line_positions.extend([p, q]);
                }
                let n = mesh.positions.len() as u32;
                mesh.face_of_triangle.push(n / 3);
                mesh.indices.extend([n, n + 1, n + 2]);
                mesh.positions.extend(t);
                mesh.normals.extend([[0.0, 0.0, 1.0]; 3]);
            }
        }
        mesh
    }

    #[test]
    fn what_is_round_in_many_flat_faces_is_drawn_round() {
        let few = drum(24);
        assert_eq!(eased(few.clone()), few);
        let many = drum(300);
        let seen = eased(many.clone());
        assert_eq!(seen.positions, many.positions);
        assert_eq!(seen.face_of_triangle, many.face_of_triangle);
        assert!(seen.line_indices.is_empty() && seen.edge_of_line.is_empty());
        for (p, n) in seen.positions.iter().zip(&seen.normals) {
            let out = p[0] * n[0] + p[1] * n[1];
            assert!(out > 0.999, "{p:?} {n:?}");
        }
    }
}
