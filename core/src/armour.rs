//! A shape of sections made into a frame and the hollow armour over it.
//!
//! The frame is a bar down the middle. The armour is a shell in two halves,
//! front and back, that press onto the bar where two ribs hold it, so nothing
//! has to be glued and the joints between frames are left to turn.

use crate::bench::{ASKEW, Bench};
use crate::document::{Document, Node, NodeId, Result};
use crate::sections::Sections;
use w3d_kernel::{Aabb, Body, GeometryKernel, KernelError, Mat4, Mesh, Quality, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Armour {
    pub wall: f64,
    /// How thick the bar is, where the shape has room for it.
    pub frame: f64,
    /// How much wider the ribs are than the bar. Below nothing they grip.
    pub fit: f64,
}

/// What an armoured part is made of, by the names they are found by.
const FRAME: &str = "frame";
const HALVES: [&str; 2] = ["front", "back"];

/// `thigh_l` and `frame` are `thigh_frame_l`: the side stays at the end, where
/// everything that works on both sides looks for it.
pub(crate) fn piece(name: &str, what: &str) -> String {
    let (stem, side) = sided(name);
    format!("{stem}_{what}{side}")
}

/// A name and the side it ends in, if it does.
fn sided(name: &str) -> (&str, &str) {
    let sides = ["_l", "_r", " L", " R", ".l", ".r"];
    let side = sides.into_iter().find(|s| name.ends_with(s)).unwrap_or("");
    (&name[..name.len() - side.len()], side)
}

/// The other way round for a piece that was given a number: `finger_2_l` is
/// the second of `finger_l`.
pub(crate) fn numbered(name: &str) -> (String, Option<usize>) {
    let (stem, side) = sided(name);
    let split = stem.rsplit_once('_');
    match split.and_then(|(of, n)| Some((of, n.parse().ok()?))) {
        Some((of, n)) => (format!("{of}{side}"), Some(n)),
        None => (name.to_owned(), None),
    }
}

impl Sections {
    /// The bar that fits inside: how thick, and from which height to which. It
    /// is straight whatever the shape does, and is thinner where it would
    /// otherwise come out of a bent one.
    fn bar(&self, thick: f64) -> Option<(f64, f64, f64)> {
        let (first, last) = self.ends()?;
        let long = last.z - first.z;
        let runs = |thick: f64| {
            let fits = |s: &&crate::sections::Section| {
                let axis = first + (last - first) * ((s.height - first.z) / long);
                let corner = |off: f64, across: f64| (off.abs() + thick / 2.0) / (across / 2.0);
                let (x, y) = (
                    corner(axis.x - s.right, s.width),
                    corner(axis.y - s.back, s.depth),
                );
                x * x + y * y <= 1.0
            };
            let mut best: Option<(f64, f64)> = None;
            for run in self.list.split(|s| !fits(&s)) {
                if let [low, .., high] = run
                    && best.is_none_or(|(a, b)| high.height - low.height > b - a)
                {
                    best = Some((low.height, high.height));
                }
            }
            best
        };
        // Long enough to hold the armour before it is as thick as was asked.
        (0..20)
            .map(|i| thick * 0.9f64.powi(i))
            .filter_map(|t| runs(t).map(|(low, high)| (t, low, high)))
            .find(|(_, low, high)| high - low >= long * 0.7)
    }
}

fn corner(p: &[f32; 3]) -> Vec3 {
    Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

/// What is within a closed mesh.
fn volume(mesh: &Mesh) -> f64 {
    let at = |i: u32| corner(&mesh.positions[i as usize]);
    let of = |t: &[u32; 3]| at(t[0]).dot(at(t[1]).cross(at(t[2])));
    mesh.indices.as_chunks::<3>().0.iter().map(of).sum::<f64>() / 6.0
}

fn seen<K: GeometryKernel>(bench: &Bench<'_, K>, body: Body) -> Result<Mesh> {
    let large = bench.kernel.bounds(body)?.size().length();
    Ok(bench
        .kernel
        .tessellate(body, Quality::new(large * 5.0e-4, 0.35))?)
}

struct Made {
    frame: Body,
    halves: [Body; 2],
}

fn made<K: GeometryKernel>(
    bench: &mut Bench<'_, K>,
    outside: Body,
    inside: &Sections,
    place: &Mat4,
    worn: &Armour,
) -> Result<Made> {
    let thin = || KernelError::Degenerate("this part is too thin for a frame and that wall");
    let (thick, low, high) = inside.bar(worn.frame).ok_or_else(thin)?;
    let (first, last) = inside.ends().ok_or_else(thin)?;
    let up = (last - first).normalize(0.0).ok_or_else(thin)?;
    let along = |z: f64| first + up * ((z - first.z) / up.z);
    // Down the middle of the shape, with the front half before it.
    let back = up.cross(Vec3::X).normalize(0.0).ok_or_else(thin)?;
    let right = back.cross(up);
    let from = along(low);
    let long = (along(high) - from).length();
    let axes = place.mul(&Mat4([
        [right.x, back.x, up.x, from.x],
        [right.y, back.y, up.y, from.y],
        [right.z, back.z, up.z, from.z],
        [0.0, 0.0, 0.0, 1.0],
    ]));
    let far = (last - first).length() * 4.0 + inside.reach_out() * 4.0;

    let half = thick / 2.0;
    let frame = bench.block(
        Vec3::new(-half, -half, 0.0),
        Vec3::new(half, half, long),
        &axes,
    )?;

    let (profiles, planes) = inside.profiles();
    let hollow = bench.kernel.loft(&profiles, &planes)?;
    let mut hollow = bench.put(hollow, place)?;
    // What is not hollowed holds the bar.
    let rib = (worn.wall * 1.5).min(long * 0.15);
    for at in [0.25, 0.75] {
        let z = long * at;
        let slab = bench.block(
            Vec3::new(-far, -far, z - rib / 2.0),
            Vec3::new(far, far, z + rib / 2.0),
            &axes,
        )?;
        hollow = bench.less(hollow, slab)?;
    }
    let shell = bench.less(outside, hollow)?;
    // Tight across, where it grips, and with a little to spare the other way,
    // so that the halves close.
    let (across, deep) = (half + worn.fit / 2.0, half + worn.wall * 0.05);
    let slot = bench.block(
        Vec3::new(-across, -deep, -worn.wall * 0.1),
        Vec3::new(across, deep, long + worn.wall * 0.1),
        &axes,
    )?;
    let shell = bench.less(shell, slot)?;
    // Where they part is moved by less than can be seen until both come out
    // right: a cut along a line that is there already can take nothing, or
    // everything, and say that it worked.
    let whole = volume(&seen(bench, shell)?);
    let (at, square) = (place.transform_point(from), place.transform_vector(back));
    let square = square.normalize(0.0).ok_or_else(thin)?;
    for off in [0.0, 0.02, -0.02, 0.05, -0.05, 0.1, -0.1] {
        let split = off * worn.wall;
        let mut side = |low: f64, high: f64| -> Result<Body> {
            let other =
                bench.block(Vec3::new(-far, low, -far), Vec3::new(far, high, far), &axes)?;
            bench.less(shell, other)
        };
        let halves = [side(split, far)?, side(-far, split)?];
        let meshes = [seen(bench, halves[0])?, seen(bench, halves[1])?];
        let within = |mesh: &Mesh, way: f64| {
            let over = |p: &[f32; 3]| (corner(p) - at).dot(square) * way;
            let most = mesh.positions.iter().map(over).fold(0.0, f64::max);
            !mesh.positions.is_empty() && most < worn.wall * 0.2
        };
        let both = volume(&meshes[0]) + volume(&meshes[1]);
        if within(&meshes[0], 1.0) && within(&meshes[1], -1.0) && (both / whole - 1.0).abs() < 0.05
        {
            return Ok(Made { frame, halves });
        }
    }
    Err(KernelError::Failed("the armour could not be parted in two".into()).into())
}

impl<K: GeometryKernel> Document<K> {
    /// Makes a shape of sections into a group of the same name: a frame, and
    /// the two halves of the armour over it. The frame is what is returned.
    pub fn armour(&mut self, id: NodeId, worn: &Armour) -> Result<NodeId> {
        let node = self.node(id)?.clone();
        let Some(shape) = node.shape.clone() else {
            return Err(KernelError::Degenerate("armour is made from a shape of clay").into());
        };
        let numbers = [worn.wall, worn.frame, worn.fit];
        if !numbers.iter().all(|v| v.is_finite()) || worn.wall <= 0.0 || worn.frame <= 0.0 {
            return Err(KernelError::Degenerate("armour needs a wall and a frame").into());
        }
        // The wall is measured in the document, whatever was done to the shape.
        let larger = shape.place.transform_vector(Vec3::Z).length();
        let own = Armour {
            wall: worn.wall / larger,
            frame: worn.frame / larger,
            fit: worn.fit / larger,
        };
        let Some(inside) = shape.sections.inset(own.wall) else {
            return Err(KernelError::Degenerate("this part is too thin for that wall").into());
        };
        let tolerance = self.tolerance();
        let mut bench = Bench {
            kernel: self.kernel_mut(),
            made: Vec::new(),
            at: Vec3::ZERO,
            askew: ASKEW[0],
            tolerance,
        };
        let made = made(&mut bench, node.body, &inside, &shape.place, &own);
        for body in bench.made {
            self.track(body);
        }
        let made = made?;

        self.begin_transaction("Armour");
        let parent = self.parent_of(id);
        self.remake(id, "Frame", made.frame);
        let frame = piece(&node.name, FRAME);
        let done = (|| {
            self.rename(id, frame)?;
            self.set_color(id, Some([0x1c, 0x1c, 0x20]))?;
            let group = self.add_group(node.name.clone());
            self.reparent(group, parent)?;
            self.reparent(id, Some(group))?;
            for (what, body) in HALVES.iter().zip(made.halves) {
                let mut half = Node::new(piece(&node.name, what), body);
                half.color = node.color;
                let half = self.add_node("Armour", half);
                self.reparent(half, Some(group))?;
            }
            Ok(id)
        })();
        self.commit_transaction();
        done
    }

    /// The halves worn over a frame, which are beside it and named after it.
    pub fn worn_over(&self, frame: NodeId) -> Vec<NodeId> {
        let Some(group) = self.parent_of(frame) else {
            return Vec::new();
        };
        let named = |id: NodeId| self.node(id).map(|n| n.name.as_str()).unwrap_or_default();
        let of = named(group);
        if named(frame) != piece(of, FRAME) {
            return Vec::new();
        }
        let is_half = |id: &NodeId| HALVES.iter().any(|h| named(*id) == piece(of, h));
        let beside = self.children_of(group).iter().copied();
        beside.filter(is_half).collect()
    }

    /// The box round a part with whatever is worn over it.
    pub fn dressed_bounds(&self, id: NodeId) -> Result<Aabb> {
        let mut all = self.bounds(id)?;
        for half in self.worn_over(id) {
            all = all.union(&self.bounds(half)?);
        }
        Ok(all)
    }

    /// The frame of an armoured part, whichever piece of it is meant, or the
    /// group of them; anything else is itself.
    pub fn frame_of(&self, id: NodeId) -> NodeId {
        let is_group = self.node(id).is_ok_and(Node::is_group);
        let Some(group) = (if is_group {
            Some(id)
        } else {
            self.parent_of(id)
        }) else {
            return id;
        };
        let frame = self
            .children_of(group)
            .iter()
            .copied()
            .find(|c| !self.worn_over(*c).is_empty());
        match frame {
            Some(frame) if is_group || self.worn_over(frame).contains(&id) => frame,
            _ => id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_keeps_its_side_at_the_end() {
        assert_eq!(piece("thigh_l", "frame"), "thigh_frame_l");
        assert_eq!(piece("head", "front"), "head_front");
        assert_eq!(numbered("finger_2_l"), (String::from("finger_l"), Some(2)));
        assert_eq!(numbered("shin_l"), (String::from("shin_l"), None));
    }

    #[test]
    fn the_inside_of_a_ball_is_a_smaller_ball() {
        let inside = Sections::clay().inset(2.0).unwrap();
        for s in &inside.list {
            let should = (64.0 - s.height * s.height).max(0.0).sqrt();
            assert!((s.width / 2.0 - should).abs() < 0.12, "{s:?} {should}");
            assert!((s.width - s.depth).abs() < 1.0e-9);
        }
        assert!(Sections::clay().inset(11.0).is_none());
        let (thick, low, high) = inside.bar(4.0).unwrap();
        assert!(thick == 4.0 && low < -5.5 && high > 5.5);
        // Bent, it is thinner and still inside.
        let mut bent = inside.clone();
        for s in &mut bent.list {
            s.back = 0.06 * s.height * s.height;
        }
        let (thin, low, high) = bent.bar(8.0).unwrap();
        assert!(thin < 8.0 && high - low > 10.0, "{thin} {low} {high}");
    }
}
