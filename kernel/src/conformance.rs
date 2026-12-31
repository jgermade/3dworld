//! One suite, run against every backend.
//!
//! A backend is only a backend if it passes this. That is what keeps the
//! kernel decision reversible: swapping OCCT for something of our own is a
//! question with an answer, and the answer is this report.
//!
//! Every assertion here has to be true of *any* correct kernel, which rules
//! out most of the interesting ones. What is checked is the contract: handles
//! stay valid when the contract says they do, bounds relate to their operands
//! the way set operations require, tessellation is well-formed and lies inside
//! the body it came from, and errors happen where they are promised.
//!
//! # The two halves, and why there are two
//!
//! Until 2026-09-05 the whole suite was the paragraph above, and a backend
//! whose `boolean` returned *the bounding box of its operands* passed it. That
//! is not a hypothetical: `TruckKernel` did exactly that, in the browser, for
//! nine days. Every assertion the suite made about a boolean was about its
//! bounds, and the bounds of a bounding box are correct.
//!
//! So there is now a second half, run only against a backend whose
//! [`GeometryKernel::does_geometry`] says `true`, and it asks the question
//! bounds cannot: **how much material is there?** The volume a tessellation
//! encloses is cheap to compute, is true of any correct kernel to within its
//! sag, and is not something bookkeeping can fake — a bounding box has a
//! volume and it is the wrong one. `FakeKernel` is excused from this half by
//! saying what it is, not by being special-cased here.
//!
//! # A backend may decline; it may not lie
//!
//! The other half of the same decision. `truck`'s boolean is real and narrow:
//! it will subtract one box from another exactly, drill a plate exactly, and
//! it cannot touch a sphere — where it panics rather than answering, so the
//! backend refuses the call before it gets there. The suite therefore accepts
//! `Err` from a boolean on the harder fixtures, and accepts nothing else: an
//! answer, once given, is held to the set-theoretic relation it claims.
//!
//! There is a floor under that, or "decline everything" would pass. Three
//! fixtures are **mandatory** — the union, difference and intersection of two
//! overlapping axis-aligned boxes, whose volumes are arithmetic — because a
//! kernel that cannot subtract one box from another is not a kernel.

use crate::{
    Aabb, Body, BooleanOp, Capability, GeometryKernel, KernelError, Mat4, Mesh, Profile, Quality,
    SketchPlane, Tolerance, Vec3,
};

pub struct Check {
    pub name: &'static str,
    pub outcome: core::result::Result<(), String>,
}

pub struct Report {
    pub kernel: &'static str,
    pub checks: Vec<Check>,
    /// Whether the geometry half ran, which is the backend's own answer to
    /// [`GeometryKernel::does_geometry`]. A report that says `false` is a
    /// report about bookkeeping: it is evidence the contract is satisfied and
    /// no evidence at all that anything was modelled.
    pub geometry: bool,
}

impl Report {
    pub fn failures(&self) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(|c| c.outcome.is_err())
    }

    pub fn passed(&self) -> bool {
        self.failures().next().is_none()
    }

    /// Panics with every failure, not just the first. A backend under
    /// development fails several checks for one reason, and seeing them
    /// together is what tells you it is one reason.
    #[track_caller]
    pub fn assert_passed(&self) {
        if self.passed() {
            return;
        }
        let half = if self.geometry {
            "contract and geometry"
        } else {
            "contract only"
        };
        let mut msg = format!(
            "{} failed {} of {} conformance checks ({half}):\n",
            self.kernel,
            self.failures().count(),
            self.checks.len()
        );
        for c in self.failures() {
            let reason = c.outcome.as_ref().err().map_or("", |e| e.as_str());
            msg.push_str(&format!("  - {}: {reason}\n", c.name));
        }
        panic!("{msg}");
    }
}

macro_rules! check {
    ($checks:expr, $name:literal, $body:block) => {
        let outcome: core::result::Result<(), String> = (|| $body)();
        $checks.push(Check {
            name: $name,
            outcome,
        });
    };
}

fn require(cond: bool, msg: impl Into<String>) -> core::result::Result<(), String> {
    if cond { Ok(()) } else { Err(msg.into()) }
}

/// Well-formedness of a mesh, independent of what it is a mesh *of*.
fn check_mesh(mesh: &Mesh, bounds: &Aabb, slack: f64) -> core::result::Result<(), String> {
    require(mesh.triangle_count() > 0, "no triangles")?;
    require(
        mesh.indices.len().is_multiple_of(3),
        format!("index count {} is not a multiple of 3", mesh.indices.len()),
    )?;
    require(
        mesh.normals.len() == mesh.positions.len(),
        format!(
            "{} normals for {} positions",
            mesh.normals.len(),
            mesh.positions.len()
        ),
    )?;
    require(
        mesh.face_of_triangle.len() == mesh.triangle_count(),
        format!(
            "{} face ids for {} triangles",
            mesh.face_of_triangle.len(),
            mesh.triangle_count()
        ),
    )?;
    if let Some(&bad) = mesh
        .indices
        .iter()
        .find(|&&i| i as usize >= mesh.positions.len())
    {
        return Err(format!(
            "index {bad} out of range for {} positions",
            mesh.positions.len()
        ));
    }
    require(
        mesh.line_indices.len().is_multiple_of(2),
        format!(
            "line index count {} is not a multiple of 2",
            mesh.line_indices.len()
        ),
    )?;
    if let Some(&bad) = mesh
        .line_indices
        .iter()
        .find(|&&i| i as usize >= mesh.line_positions.len())
    {
        return Err(format!(
            "line index {bad} out of range for {} line positions",
            mesh.line_positions.len()
        ));
    }
    for (i, p) in mesh.positions.iter().enumerate() {
        let v = Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
            return Err(format!("vertex {i} is not finite: {p:?}"));
        }
        if !bounds.contains(v, slack) {
            return Err(format!(
                "vertex {i} at {p:?} lies outside the body's bounds"
            ));
        }
    }
    Ok(())
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn boxes_close(a: &Aabb, b: &Aabb, tol: f64) -> bool {
    close(a.min.x, b.min.x, tol)
        && close(a.min.y, b.min.y, tol)
        && close(a.min.z, b.min.z, tol)
        && close(a.max.x, b.max.x, tol)
        && close(a.max.y, b.max.y, tol)
        && close(a.max.z, b.max.z, tol)
}

/// Run the suite. `tol` is the document tolerance the backend should be held
/// to; the geometric slack allowed on tessellation is derived from `quality`,
/// because a coarse mesh is *permitted* to miss the surface by its sag.
pub fn run<K: GeometryKernel>(k: &mut K, tol: Tolerance, quality: Quality) -> Report {
    let mut checks = Vec::new();
    let slack = quality.sag.max(tol.linear) * 2.0;

    check!(checks, "box bounds are exact and origin-centred", {
        let size = Vec3::new(2.0, 4.0, 6.0);
        let b = k.create_box(size).map_err(|e| e.to_string())?;
        let got = k.bounds(b).map_err(|e| e.to_string())?;
        require(
            boxes_close(&got, &Aabb::centered(size), tol.linear),
            format!("expected {:?}, got {got:?}", Aabb::centered(size)),
        )
    });

    check!(checks, "sphere bounds are symmetric about the origin", {
        let r = 3.0;
        let b = k.create_sphere(r).map_err(|e| e.to_string())?;
        let got = k.bounds(b).map_err(|e| e.to_string())?;
        let c = got.center();
        require(
            close(c.x, 0.0, slack) && close(c.y, 0.0, slack) && close(c.z, 0.0, slack),
            format!("centre {c:?} is not the origin"),
        )?;
        let s = got.size();
        require(
            close(s.x, 2.0 * r, slack) && close(s.y, 2.0 * r, slack) && close(s.z, 2.0 * r, slack),
            format!("size {s:?} does not match a radius of {r}"),
        )
    });

    check!(checks, "degenerate primitives are refused, not built", {
        require(
            k.create_sphere(0.0).is_err(),
            "a sphere of radius 0 was accepted",
        )?;
        require(
            k.create_box(Vec3::new(1.0, -1.0, 1.0)).is_err(),
            "a box with a negative extent was accepted",
        )?;
        require(
            k.create_cylinder(1.0, 0.0).is_err(),
            "a cylinder of height 0 was accepted",
        )
    });

    check!(checks, "union bounds contain both operands", {
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let b = k.create_sphere(1.5).map_err(|e| e.to_string())?;
        let (ba, bb) = (
            k.bounds(a).map_err(|e| e.to_string())?,
            k.bounds(b).map_err(|e| e.to_string())?,
        );
        let u = match k.boolean(BooleanOp::Union, a, b, tol) {
            Ok(u) => u,
            // Declining is conforming — see the note at the top of this file.
            // A backend that declines *everything* is caught by the mandatory
            // box fixtures in the geometry half, not here.
            Err(KernelError::Unsupported(_)) => return Ok(()),
            Err(e) => return Err(format!("union failed: {e}")),
        };
        let bu = k.bounds(u).map_err(|e| e.to_string())?;
        require(
            bu.contains_box(&ba, slack) && bu.contains_box(&bb, slack),
            format!("union bounds {bu:?} do not contain {ba:?} and {bb:?}"),
        )
    });

    check!(checks, "difference bounds stay within the minuend", {
        let a = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
        let b = k.create_sphere(1.0).map_err(|e| e.to_string())?;
        let ba = k.bounds(a).map_err(|e| e.to_string())?;
        let d = match k.boolean(BooleanOp::Difference, a, b, tol) {
            Ok(d) => d,
            Err(KernelError::Unsupported(_)) => return Ok(()),
            Err(e) => return Err(format!("difference failed: {e}")),
        };
        let bd = k.bounds(d).map_err(|e| e.to_string())?;
        require(
            ba.contains_box(&bd, slack),
            format!("difference bounds {bd:?} escape the minuend's {ba:?}"),
        )
    });

    check!(checks, "intersection bounds stay within both operands", {
        let a = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
        let b = k.create_sphere(1.0).map_err(|e| e.to_string())?;
        let (ba, bb) = (
            k.bounds(a).map_err(|e| e.to_string())?,
            k.bounds(b).map_err(|e| e.to_string())?,
        );
        let i = match k.boolean(BooleanOp::Intersection, a, b, tol) {
            Ok(i) => i,
            Err(KernelError::Unsupported(_)) => return Ok(()),
            Err(e) => return Err(format!("intersection failed: {e}")),
        };
        let bi = k.bounds(i).map_err(|e| e.to_string())?;
        require(
            ba.contains_box(&bi, slack) && bb.contains_box(&bi, slack),
            format!("intersection bounds {bi:?} escape {ba:?} or {bb:?}"),
        )
    });

    check!(checks, "a boolean leaves its operands valid", {
        // The whole of undo rests on this one. If a backend consumes its
        // operands, history cannot hold a previous state at all.
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let b = k.create_sphere(1.0).map_err(|e| e.to_string())?;
        let before = k.bounds(a).map_err(|e| e.to_string())?;
        // Declined or done, the operands must survive: a backend that
        // consumed them and *then* failed has taken the document with it, and
        // that is the case a suite is least likely to think of.
        match k.boolean(BooleanOp::Union, a, b, tol) {
            Ok(_) | Err(KernelError::Unsupported(_)) => {}
            Err(e) => return Err(format!("union failed: {e}")),
        }
        let after = k
            .bounds(a)
            .map_err(|e| format!("operand invalidated by the boolean: {e}"))?;
        require(
            boxes_close(&before, &after, tol.linear),
            format!("operand mutated by the boolean: {before:?} became {after:?}"),
        )?;
        k.bounds(b)
            .map(|_| ())
            .map_err(|e| format!("second operand invalidated by the boolean: {e}"))
    });

    check!(
        checks,
        "fillet creates a new body and leaves original untouched",
        {
            // Blending is declinable: a rolling-ball surface is a feature a
            // kernel either has or has not, and `TruckKernel` has not. What is
            // *not* conforming is answering with the body unchanged, which is
            // what it did until 2026-09-14 — see the geometry half, where a
            // fillet is weighed.
            let a = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
            let before = k.bounds(a).map_err(|e| e.to_string())?;
            let filleted = match k.fillet(a, 0.5) {
                Ok(b) => b,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("filleting a 4-cube at 0.5 failed: {e}")),
            };
            require(
                filleted != a,
                "fillet returned the same body handle".to_string(),
            )?;
            let after = k.bounds(a).map_err(|e| e.to_string())?;
            require(
                boxes_close(&before, &after, tol.linear),
                format!("original body mutated by fillet: {before:?} became {after:?}"),
            )
        }
    );

    check!(
        checks,
        "fillet with non-positive radius returns Degenerate",
        {
            // A backend that cannot blend at all still has to tell a bad radius
            // from a missing feature, because the two send a user to different
            // places — the same rule STEP's two directions follow.
            let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            match k.fillet(a, 0.0) {
                Err(KernelError::Degenerate(_)) => Ok(()),
                other => Err(format!("fillet with zero radius returned {other:?}")),
            }
        }
    );

    check!(checks, "a translation moves the bounds by exactly that", {
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let before = k.bounds(a).map_err(|e| e.to_string())?;
        let t = Vec3::new(10.0, -5.0, 0.25);
        let moved = k
            .transform(a, &Mat4::from_translation(t))
            .map_err(|e| e.to_string())?;
        let after = k.bounds(moved).map_err(|e| e.to_string())?;
        let expected = Aabb::new(before.min + t, before.max + t);
        require(
            boxes_close(&after, &expected, tol.linear),
            format!("expected {expected:?}, got {after:?}"),
        )
    });

    check!(checks, "a copy is independent of its original", {
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let c = k.copy(a).map_err(|e| e.to_string())?;
        require(c != a, "copy returned the same handle")?;
        k.delete(a).map_err(|e| e.to_string())?;
        k.bounds(c)
            .map(|_| ())
            .map_err(|e| format!("copy died with its original: {e}"))
    });

    check!(checks, "a deleted body is gone, and says so", {
        let a = k.create_box(Vec3::splat(1.0)).map_err(|e| e.to_string())?;
        k.delete(a).map_err(|e| e.to_string())?;
        require(k.bounds(a).is_err(), "bounds answered for a deleted body")?;
        require(
            k.tessellate(a, quality).is_err(),
            "tessellate answered for a deleted body",
        )?;
        require(
            k.delete(a).is_err(),
            "deleting twice was accepted, so handles are being reused unsafely",
        )
    });

    check!(checks, "topology is reported and is non-degenerate", {
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let t = k.topology(a).map_err(|e| e.to_string())?;
        require(t.solids >= 1, format!("{} solids", t.solids))?;
        require(t.faces >= 4, format!("only {} faces", t.faces))?;
        require(t.vertices >= 4, format!("only {} vertices", t.vertices))
    });

    check!(checks, "tessellation is well-formed and inside its body", {
        for (what, body) in [
            ("box", k.create_box(Vec3::new(2.0, 3.0, 4.0))),
            ("sphere", k.create_sphere(1.5)),
            ("cylinder", k.create_cylinder(1.0, 3.0)),
        ] {
            let body = body.map_err(|e| e.to_string())?;
            let bounds = k.bounds(body).map_err(|e| e.to_string())?;
            let mesh = k.tessellate(body, quality).map_err(|e| e.to_string())?;
            check_mesh(&mesh, &bounds, slack).map_err(|e| format!("{what}: {e}"))?;
        }
        Ok(())
    });

    check!(
        checks,
        "an edge id, where a backend reports one, names an edge of the body",
        {
            // `edge_of_line` is optional — a backend may decline to say — but a
            // *partly* filled one is not an option, because a caller that has to
            // test every lookup will stop testing. So: empty, or one entry per
            // segment, and every entry an edge this body has.
            for (what, body) in [
                ("box", k.create_box(Vec3::new(2.0, 3.0, 4.0))),
                ("cylinder", k.create_cylinder(1.0, 3.0)),
            ] {
                let body = body.map_err(|e| e.to_string())?;
                let mesh = k.tessellate(body, quality).map_err(|e| e.to_string())?;
                if mesh.edge_of_line.is_empty() {
                    continue;
                }
                require(
                    mesh.edge_of_line.len() == mesh.line_count(),
                    format!(
                        "on the {what}, edge_of_line has {} entries for {} segments",
                        mesh.edge_of_line.len(),
                        mesh.line_count()
                    ),
                )?;
                let highest = mesh.edge_of_line.iter().copied().max().unwrap_or(0);
                require(
                    highest != u32::MAX,
                    format!("on the {what}, a segment reports no edge while others do"),
                )?;

                // Every id is an edge this body has. Deliberately *not* also
                // "and every edge has a segment": an edge can be degenerate, or
                // carry no polyline, and contribute nothing to a wireframe — so
                // a gap in the ids used is a conforming backend describing its
                // own solid, and a check that forbade one would fail correct
                // code. What must hold is that no id points past the end.
                let edges = k.topology(body).map_err(|e| e.to_string())?.edges;
                require(
                    highest < edges,
                    format!("on the {what}, a segment names edge {highest} of a body with {edges}"),
                )?;

                // And the accessor agrees with the field, which is the only
                // form in which a caller ever reads it.
                require(
                    mesh.edge_of_line(0).is_some(),
                    format!("on the {what}, edge_of_line is full but the accessor declines it"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "a face id names one connected region of the surface",
        {
            // Contract, not geometry: `face_of_triangle` is what a selection, an
            // ID-buffer pick and a per-face fillet are all stored against, so an id
            // that spans two separate patches means a click on one of them lands on
            // both. True of any backend that answers the question at all, including
            // one whose faces are the sides of a bounding box.
            for (what, body) in [
                ("box", k.create_box(Vec3::new(2.0, 3.0, 4.0))),
                ("cylinder", k.create_cylinder(1.0, 3.0)),
            ] {
                let body = body.map_err(|e| e.to_string())?;
                let mesh = k.tessellate(body, quality).map_err(|e| e.to_string())?;
                let bounds = k.bounds(body).map_err(|e| e.to_string())?;
                let extent = bounds
                    .size()
                    .axis(0)
                    .max(bounds.size().axis(1))
                    .max(bounds.size().axis(2));
                for f in census(&mesh, extent * 1.0e-5) {
                    require(
                        f.regions == 1,
                        format!(
                            "on the {what}, face {} covers {} disconnected regions \
                         of the surface",
                            f.id, f.regions
                        ),
                    )?;
                }
            }
            Ok(())
        }
    );

    check!(checks, "tessellation is deterministic", {
        // Not a nicety: it is what makes a fixture suite mean anything, and it
        // is the property relaxed SIMD below the seam would quietly destroy.
        let a = k.create_cylinder(1.0, 2.0).map_err(|e| e.to_string())?;
        let first = k.tessellate(a, quality).map_err(|e| e.to_string())?;
        let second = k.tessellate(a, quality).map_err(|e| e.to_string())?;
        require(
            first == second,
            "the same body tessellated twice at the same quality gave two meshes",
        )
    });

    check!(checks, "quality changes the mesh, not the model", {
        let a = k.create_sphere(1.0).map_err(|e| e.to_string())?;
        let bounds = k.bounds(a).map_err(|e| e.to_string())?;
        let coarse = k
            .tessellate(a, Quality::new(0.5, 1.0))
            .map_err(|e| e.to_string())?;
        let fine = k
            .tessellate(a, Quality::new(0.001, 0.05))
            .map_err(|e| e.to_string())?;
        require(
            fine.triangle_count() >= coarse.triangle_count(),
            format!(
                "finer quality gave fewer triangles: {} against {}",
                fine.triangle_count(),
                coarse.triangle_count()
            ),
        )?;
        let after = k.bounds(a).map_err(|e| e.to_string())?;
        require(
            boxes_close(&bounds, &after, tol.linear),
            "tessellating changed the body",
        )
    });

    check!(checks, "a saved body loads back the same", {
        let plate = k
            .create_box(Vec3::new(4.0, 4.0, 4.0))
            .map_err(|e| e.to_string())?;
        let drill = k.create_cylinder(1.0, 8.0).map_err(|e| e.to_string())?;
        // Something with a curved face and a seam, so a backend that only
        // round-trips planes does not pass.
        let a = k
            .boolean(BooleanOp::Difference, plate, drill, tol)
            .map_err(|e| e.to_string())?;
        let before = k.topology(a).map_err(|e| e.to_string())?;
        let bounds = k.bounds(a).map_err(|e| e.to_string())?;

        let bytes = k.save_body(a).map_err(|e| e.to_string())?;
        require(!bytes.is_empty(), "save_body produced nothing")?;

        let b = k.load_body(&bytes).map_err(|e| e.to_string())?;
        require(b != a, "load_body returned the body it was given")?;
        require(
            k.topology(b).map_err(|e| e.to_string())? == before,
            "the topology changed across a save and a load",
        )?;
        require(
            boxes_close(
                &k.bounds(b).map_err(|e| e.to_string())?,
                &bounds,
                tol.linear,
            ),
            "the bounds changed across a save and a load",
        )?;
        // The original must survive, like every other operation's operands.
        require(
            k.topology(a).map_err(|e| e.to_string())? == before,
            "saving consumed the body",
        )
    });

    check!(
        checks,
        "filleting and chamfering work on valid primitives and refuse zero or excessive distance",
        {
            let b = k
                .create_box(Vec3::new(10.0, 10.0, 10.0))
                .map_err(|e| e.to_string())?;
            require(k.fillet(b, 0.0).is_err(), "zero radius fillet accepted")?;
            require(k.chamfer(b, 0.0).is_err(), "zero distance chamfer accepted")?;
            require(
                k.fillet(b, 100.0).is_err(),
                "excessive radius fillet accepted",
            )?;
            require(
                k.chamfer(b, 100.0).is_err(),
                "excessive distance chamfer accepted",
            )?;

            // Declinable, like STEP: a backend with no blending answers
            // `Unsupported` from both. What it may not do is refuse one and
            // offer the other, which would leave a user able to round an edge
            // and not to cut it, or the reverse.
            match (k.fillet(b, 1.0), k.chamfer(b, 1.0)) {
                (Ok(f), Ok(c)) => {
                    require(f != b, "fillet returned same handle")?;
                    require(c != b, "chamfer returned same handle")
                }
                (Err(KernelError::Unsupported(_)), Err(KernelError::Unsupported(_))) => Ok(()),
                (f, c) => Err(format!(
                    "one of the two edge operations is offered and the other is not: \
                     fillet {f:?}, chamfer {c:?}"
                )),
            }
        }
    );

    check!(
        checks,
        "a per-edge blend names edges, refuses an empty selection and an id no edge has",
        {
            let b = k
                .create_box(Vec3::new(10.0, 10.0, 10.0))
                .map_err(|e| e.to_string())?;

            // The empty case is the one worth a check of its own. "Blend the
            // edges I selected" with an empty selection must not mean "blend
            // all of them": that reading is a wrong answer a user sees as a
            // ruined part, and it is the reading the whole-solid `fillet` makes
            // unavoidable if this method does not exist.
            match k.fillet_edges(b, &[], 1.0) {
                Err(KernelError::Degenerate(_)) | Err(KernelError::Unsupported(_)) => Ok(()),
                other => Err(format!("an empty edge selection returned {other:?}")),
            }?;
            match k.chamfer_edges(b, &[], 1.0) {
                Err(KernelError::Degenerate(_)) | Err(KernelError::Unsupported(_)) => Ok(()),
                other => Err(format!("an empty edge selection returned {other:?}")),
            }?;

            // An id past the end is a bad argument. `u32::MAX` is the id a
            // caller gets from a mesh whose backend does not say which edge a
            // line came from, so it is the one that will actually arrive.
            match k.fillet_edges(b, &[u32::MAX], 1.0) {
                Err(KernelError::Degenerate(_)) | Err(KernelError::Unsupported(_)) => Ok(()),
                other => Err(format!("an edge id no edge has returned {other:?}")),
            }?;

            require(
                k.fillet_edges(b, &[0], 0.0).is_err(),
                "zero radius per-edge fillet accepted",
            )?;

            // Declinable with the whole-solid pair, and only with it. A build
            // that offers one form and not the other leaves a user able to
            // round everything and not one edge, which is the bug this work
            // exists to remove rather than a limitation to live with.
            let whole = k.fillet(b, 1.0);
            match (k.fillet_edges(b, &[0], 1.0), k.chamfer_edges(b, &[0], 1.0)) {
                (Ok(f), Ok(c)) => {
                    require(f != b, "per-edge fillet returned the operand's handle")?;
                    require(c != b, "per-edge chamfer returned the operand's handle")?;
                    require(
                        whole.is_ok(),
                        "a backend blends named edges but declines the whole solid".to_string(),
                    )
                }
                (Err(KernelError::Unsupported(_)), Err(KernelError::Unsupported(_))) => require(
                    matches!(whole, Err(KernelError::Unsupported(_))),
                    "a backend declines a per-edge blend but offers the whole-solid one"
                        .to_string(),
                ),
                (f, c) => Err(format!(
                    "one per-edge blend is offered and the other is not: \
                     fillet_edges {f:?}, chamfer_edges {c:?}"
                )),
            }
        }
    );

    check!(
        checks,
        "extruding 2D profiles produces valid solids and refuses zero or negative distances",
        {
            let rect = Profile::Rectangle {
                width: 10.0,
                height: 10.0,
            };
            require(
                k.extrude(&rect, 0.0).is_err(),
                "zero distance extrusion accepted",
            )?;
            require(
                k.extrude(&rect, -5.0).is_err(),
                "negative distance extrusion accepted",
            )?;

            let b = match k.extrude(&rect, 20.0) {
                Ok(b) => b,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("extruding a 10 x 10 by 20 failed: {e}")),
            };
            let bounds = k.bounds(b).map_err(|e| e.to_string())?;
            // On the plane, not straddling it: the trait extrudes a profile on
            // the XY plane along +Z, so a 20-deep extrusion runs from 0 to 20.
            // This check asserted the centred box until 2026-09-14, which is
            // what both backends happened to do because both called
            // `create_box` with the profile's numbers.
            require(
                boxes_close(
                    &bounds,
                    &Aabb::new(Vec3::new(-5.0, -5.0, 0.0), Vec3::new(5.0, 5.0, 20.0)),
                    tol.linear,
                ),
                format!("extrusion bounds mismatch: got {bounds:?}"),
            )
        }
    );

    check!(
        checks,
        "bytes from another kernel are refused, not guessed at",
        {
            // A file written by a different backend must fail loudly. The
            // alternative is a document that opens and is quietly wrong, which is
            // the worst outcome a file format has.
            let refused = k.load_body(b"this is not any kernel's geometry");
            require(refused.is_err(), "nonsense loaded as a body")?;
            match refused {
                Err(KernelError::Unsupported(_) | KernelError::Failed(_)) => Ok(()),
                Err(e) => Err(format!(
                    "refused, but as `{e}` — a caller cannot tell a foreign file \
                     from a damaged one"
                )),
                Ok(_) => unreachable!("checked above"),
            }
        }
    );

    check!(
        checks,
        "the geometry format is named and looks like a version",
        {
            let format = k.geometry_format();
            require(!format.is_empty(), "the geometry format has no name")?;
            require(
                format.chars().any(|c| c.is_ascii_digit()),
                format!("`{format}` carries no version, so it cannot be changed safely"),
            )
        }
    );

    // ---- interchange ---------------------------------------------------
    //
    // A backend may honestly not do STEP, so these four read as conditionals.
    // None of them *skips*: every branch asserts something, because a check
    // that quietly does nothing on one backend is a check that reads as a pass
    // on the backend it was written for — and this repository has already
    // written down once that a skipped test looks like a passed test.

    check!(
        checks,
        "STEP is offered in both directions, or in neither",
        {
            let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            let writes = !matches!(k.export_step(&[a]), Err(KernelError::Unsupported(_)));
            let reads = !matches!(k.import_step(NOT_STEP), Err(KernelError::Unsupported(_)));
            require(
                writes == reads,
                if writes {
                    "this kernel writes STEP and refuses to read it: a door that \
                 only opens outwards"
                } else {
                    "this kernel reads STEP and refuses to write it, so a user's \
                 work goes in and does not come out"
                },
            )
        }
    );

    check!(checks, "a solid survives a STEP export and import", {
        let plate = k
            .create_box(Vec3::new(4.0, 4.0, 4.0))
            .map_err(|e| e.to_string())?;
        let drill = k.create_cylinder(1.0, 8.0).map_err(|e| e.to_string())?;
        // A curved face and a seam, so a backend that only survives planes
        // does not pass — the same shape the save/load check uses.
        let a = k
            .boolean(BooleanOp::Difference, plate, drill, tol)
            .map_err(|e| e.to_string())?;
        let bounds = k.bounds(a).map_err(|e| e.to_string())?;
        let solids = k.topology(a).map_err(|e| e.to_string())?.solids;

        let bytes = match k.export_step(&[a]) {
            Ok(bytes) => bytes,
            // Refusing is conforming. The check above has already held this
            // kernel to refusing in the other direction too, so nothing is
            // being let through here.
            Err(KernelError::Unsupported(_)) => return Ok(()),
            Err(e) => return Err(format!("export failed: {e}")),
        };
        require(
            bytes.starts_with(b"ISO-10303-21"),
            "the bytes do not begin `ISO-10303-21`, which is the first thing \
             every STEP file says about itself",
        )?;

        let imported = k
            .import_step(&bytes)
            .map_err(|e| format!("this kernel could not read back what it just wrote: {e}"))?;
        imported.validate()?;
        require(
            imported.bodies.len() == 1,
            format!("one solid went out and {} came back", imported.bodies.len()),
        )?;
        let b = imported.bodies[0].body;

        // Bounds and the solid count, and deliberately **not** the face, edge
        // and vertex counts. STEP is a boundary description, and nothing in it
        // obliges a reader to split the faces the way the writer did: a
        // cylindrical face may arrive as two half-cylinders, a seam may move.
        // Asserting the topology here would be asserting that two
        // implementations of a 700-page standard agree on something the
        // standard does not require, and the first failure would be a correct
        // kernel failing a wrong check. What a caller may rely on is that a
        // solid comes back a solid, in the same place, at the same size.
        require(
            k.topology(b).map_err(|e| e.to_string())?.solids == solids,
            "the solid count changed across a STEP round-trip",
        )?;
        require(
            boxes_close(&k.bounds(b).map_err(|e| e.to_string())?, &bounds, slack),
            format!(
                "the bounds moved across a STEP round-trip: {bounds:?} became {:?}",
                k.bounds(b)
            ),
        )?;
        require(
            k.bounds(a).is_ok(),
            "exporting consumed the body it was given",
        )
    });

    check!(
        checks,
        "two solids in one file come back as two, in a tree that holds together",
        {
            // The round-trip above sends one solid, which is the case where a
            // tree cannot be wrong. Two is the smallest file that has an
            // arrangement at all, and it is also the first check here that
            // holds a backend to returning *both* — a reader that transfers
            // the first root and stops passes everything above this.
            let small = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            let large = k.create_box(Vec3::splat(6.0)).map_err(|e| e.to_string())?;
            let wanted = [
                k.bounds(small).map_err(|e| e.to_string())?,
                k.bounds(large).map_err(|e| e.to_string())?,
            ];

            let bytes = match k.export_step(&[small, large]) {
                Ok(bytes) => bytes,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("export of two bodies failed: {e}")),
            };
            let imported = k
                .import_step(&bytes)
                .map_err(|e| format!("two solids were written and could not be read back: {e}"))?;
            imported.validate()?;
            require(
                imported.bodies.len() == 2,
                format!(
                    "two solids went out and {} came back",
                    imported.bodies.len()
                ),
            )?;

            // Which order they arrive in is the reader's business, so this
            // matches by size rather than by index. What it will not accept is
            // the same solid twice — the failure a flattening walk produces,
            // and one that a count alone cannot see.
            for want in &wanted {
                let matches = imported
                    .bodies
                    .iter()
                    .filter(|b| {
                        k.bounds(b.body)
                            .is_ok_and(|got| boxes_close(&got, want, slack))
                    })
                    .count();
                require(
                    matches == 1,
                    format!("{matches} of the two imported solids are the size of {want:?}"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "bytes that are not STEP are refused by the right name",
        {
            // Two different sentences to a user — "this build cannot read STEP"
            // and "this file is not STEP" — and they send them to two different
            // places. A backend that answers `Unsupported` for a corrupt file
            // sends somebody looking for a different build of the program.
            let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            let does_step = !matches!(k.export_step(&[a]), Err(KernelError::Unsupported(_)));
            match (does_step, k.import_step(NOT_STEP)) {
                (_, Ok(imported)) => Err(format!(
                    "{} bodies came out of {} bytes of prose",
                    imported.bodies.len(),
                    NOT_STEP.len()
                )),
                (true, Err(KernelError::Failed(_))) => Ok(()),
                (true, Err(e)) => Err(format!(
                    "a kernel that does STEP refused a non-STEP file as `{e}`, \
                     which says the build cannot read STEP at all"
                )),
                (false, Err(KernelError::Unsupported(_))) => Ok(()),
                (false, Err(e)) => Err(format!(
                    "a kernel that does not do STEP refused as `{e}`, which \
                     says the file was at fault"
                )),
            }
        }
    );

    check!(
        checks,
        "exporting nothing, or a body that is gone, is refused before anything is written",
        {
            match k.export_step(&[]) {
                Ok(bytes) => {
                    return Err(format!(
                        "{} bytes of STEP for no bodies at all",
                        bytes.len()
                    ));
                }
                Err(KernelError::Degenerate(_) | KernelError::Unsupported(_)) => {}
                Err(e) => return Err(format!("no bodies was refused, but as `{e}`")),
            }
            let gone = k.create_box(Vec3::splat(1.0)).map_err(|e| e.to_string())?;
            let alive = k.create_box(Vec3::splat(1.0)).map_err(|e| e.to_string())?;
            k.delete(gone).map_err(|e| e.to_string())?;
            // The live body first, so that a backend which writes as it walks
            // has already written something by the time it meets the stale
            // handle. A file with half a document in it is worse than no file.
            match k.export_step(&[alive, gone]) {
                Ok(bytes) => Err(format!(
                    "{} bytes of STEP written for a document containing a \
                     deleted body",
                    bytes.len()
                )),
                Err(KernelError::UnknownBody(_) | KernelError::Unsupported(_)) => Ok(()),
                Err(e) => Err(format!("a deleted body was refused, but as `{e}`")),
            }
        }
    );

    check!(
        checks,
        "revolve produces a non-empty body with valid bounds",
        {
            let prof = Profile::Rectangle {
                width: 10.0,
                height: 20.0,
            };
            // The axis stands clear of the profile. It ran through the middle
            // until 2026-09-14, which sweeps each half of the profile over the
            // other: the result covers itself twice and is not a solid.
            // OpenCASCADE refuses it outright — correctly — and the only reason
            // this check ever passed is that the backend was substituting a
            // cylinder for the profile and never revolving anything.
            let body = match k.revolve(
                &prof,
                Vec3::new(-20.0, 0.0, 0.0),
                Vec3::Y,
                std::f64::consts::PI * 2.0,
            ) {
                Ok(body) => body,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("revolving a 10 x 20 rectangle failed: {e}")),
            };
            let bounds = k.bounds(body).map_err(|e| e.to_string())?;
            require(!bounds.is_empty(), "revolved body bounds are empty")?;
            let mesh = k
                .tessellate(body, Quality::display_default())
                .map_err(|e| e.to_string())?;
            check_mesh(&mesh, &bounds, 1e-4)
        }
    );

    check!(
        checks,
        "sweep produces a non-empty body with valid bounds",
        {
            let prof = Profile::Circle { radius: 5.0 };
            let pts = [Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0)];
            let body = k.sweep(&prof, &pts).map_err(|e| e.to_string())?;
            let bounds = k.bounds(body).map_err(|e| e.to_string())?;
            require(!bounds.is_empty(), "swept body bounds are empty")?;
            let mesh = k
                .tessellate(body, Quality::display_default())
                .map_err(|e| e.to_string())?;
            check_mesh(&mesh, &bounds, 1e-4)
        }
    );

    check!(
        checks,
        "loft produces a non-empty body with valid bounds",
        {
            let profiles = [
                Profile::Circle { radius: 10.0 },
                Profile::Circle { radius: 5.0 },
            ];
            let planes = [
                crate::SketchPlane::default(),
                crate::SketchPlane {
                    origin: Vec3::new(0.0, 0.0, 20.0),
                    x_axis: Vec3::X,
                    y_axis: Vec3::Y,
                },
            ];
            let body = match k.loft(&profiles, &planes) {
                Ok(body) => body,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("lofting two discs failed: {e}")),
            };
            let bounds = k.bounds(body).map_err(|e| e.to_string())?;
            require(!bounds.is_empty(), "lofted body bounds are empty")?;
            let mesh = k
                .tessellate(body, Quality::display_default())
                .map_err(|e| e.to_string())?;
            check_mesh(&mesh, &bounds, 1e-4)
        }
    );

    check!(
        checks,
        "what a backend says it can do is what it does, in both directions",
        {
            // The check that makes `supports` worth asking. A query nothing
            // holds to the code is a second opinion about the backend kept in
            // a different file, and it goes stale the first time an operation
            // learns or forgets something — silently, because the only symptom
            // is a button in the wrong state, and a button that is wrongly
            // *disabled* is never reported as a bug by the user who needed it.
            //
            // Both directions, and the second one is the one that costs
            // something: a `false` the backend then performs is as much a lie
            // as a `true` it declines. Without it a backend passes by saying
            // `false` to everything, which is exactly the migration a busy
            // author would write.
            //
            // `Unsupported` alone is the contradiction. A probe answering
            // `Degenerate` or `Failed` was *attempted* — the operation exists
            // and did not like this input — and that is what `true` claimed.
            // Reading any `Err` as a decline would fail a correct backend
            // whose probe fixture happens to be hard for it.
            for cap in Capability::ALL {
                let before = k.supports(cap);
                let declined = probe_declines(k, cap)?;
                // A capability is a property of the build, so asking twice
                // across an operation must not change the answer. A backend
                // that lowered a flag after a failure would describe a state
                // no caller can reason about and no UI can show.
                require(
                    k.supports(cap) == before,
                    format!(
                        "supports({cap}) changed from {before} to {} after being probed",
                        !before
                    ),
                )?;
                match (before, declined) {
                    (true, true) => {
                        return Err(format!(
                            "the backend says it does {cap} and answered Unsupported when asked to"
                        ));
                    }
                    (false, false) => {
                        return Err(format!(
                            "the backend says it does not do {cap} and then did it"
                        ));
                    }
                    _ => {}
                }
            }
            Ok(())
        }
    );

    if k.does_geometry() {
        geometry_checks(k, tol, quality, &mut checks);
    }

    Report {
        kernel: k.name(),
        checks,
        geometry: k.does_geometry(),
    }
}

/// Ask a backend to *do* `cap`, and report only whether it declined.
///
/// `Ok(true)` means the operation answered [`KernelError::Unsupported`];
/// `Ok(false)` means it did something else, which includes succeeding and
/// includes failing on the merits. `Err` is reserved for the fixture itself
/// falling over — a box that cannot be made is not a verdict about a
/// capability, and reporting it as one would blame the wrong method.
///
/// **Each probe is the smallest call that can only be refused for the reason
/// the capability names**, which is what makes the two directions of the check
/// meaningful:
///
/// - The blend probe is one radius on one box, well inside its bounds, because
///   a radius a solid cannot take is `Degenerate` and would read as "attempted"
///   either way — true, and uninformative.
/// - The sweep probe has **three** points and the loft probe **three**
///   sections, since those are the counts the capabilities are named for. A
///   two-point sweep is a different operation that `TruckKernel` performs, and
///   probing with one would have it claim a capability it has not got.
/// - The STEP import probe is deliberately handed prose. A backend that reads
///   STEP answers `Failed` — it tried, and those are not STEP bytes — and one
///   that does not answers `Unsupported`, so the two are told apart by the
///   distinction the contract already draws rather than by a valid fixture
///   this file would have to carry.
/// - [`Capability::EdgeIdentity`] is not an operation, so "declined" is
///   `edge_of_line` reporting `None`: the same answer a caller gets, through
///   the same accessor, rather than an inspection of the vector's length.
fn probe_declines<K: GeometryKernel>(
    k: &mut K,
    cap: Capability,
) -> core::result::Result<bool, String> {
    let unsupported = |r: &crate::Result<Body>| matches!(r, Err(KernelError::Unsupported(_)));
    let b = k
        .create_box(Vec3::splat(10.0))
        .map_err(|e| format!("the probe's own box could not be built: {e}"))?;
    match cap {
        // All four, and not one of them standing for the rest: the contract
        // binds them together, so a backend that declines three and performs
        // the fourth is broken in a way a single probe would not see.
        Capability::Blend => {
            let r = [
                k.fillet(b, 1.0),
                k.chamfer(b, 1.0),
                k.fillet_edges(b, &[0], 1.0),
                k.chamfer_edges(b, &[0], 1.0),
            ];
            let declined = r.iter().filter(|x| unsupported(x)).count();
            if declined != 0 && declined != 4 {
                return Err(format!(
                    "{declined} of the four blends answered Unsupported; \
                     the contract binds them into one capability, so it must be 0 or 4: {r:?}"
                ));
            }
            Ok(declined == 4)
        }
        // Face 0 exists on any box, so a refusal here is about hollowing
        // rather than about the id.
        Capability::Shell => Ok(unsupported(&k.shell(b, 0, 1.0))),
        Capability::BentSweep => {
            let path = [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 10.0),
                Vec3::new(10.0, 0.0, 20.0),
            ];
            let profile = Profile::Circle { radius: 2.0 };
            Ok(unsupported(&k.sweep(&profile, &path)))
        }
        Capability::MultiSectionLoft => {
            let profiles = [
                Profile::Circle { radius: 4.0 },
                Profile::Circle { radius: 2.0 },
                Profile::Circle { radius: 3.0 },
            ];
            let planes = [
                SketchPlane {
                    origin: Vec3::new(0.0, 0.0, 0.0),
                    ..SketchPlane::default()
                },
                SketchPlane {
                    origin: Vec3::new(0.0, 0.0, 5.0),
                    ..SketchPlane::default()
                },
                SketchPlane {
                    origin: Vec3::new(0.0, 0.0, 10.0),
                    ..SketchPlane::default()
                },
            ];
            Ok(matches!(
                k.loft(&profiles, &planes),
                Err(KernelError::Unsupported(_))
            ))
        }
        Capability::SteppedLoft => Ok(unsupported(&k.stack(&stepped()))),
        Capability::SmoothProfile => Ok(matches!(
            k.extrude(
                &Profile::Smooth {
                    vertices: ellipse(4.0, 3.0),
                },
                5.0
            ),
            Err(KernelError::Unsupported(_))
        )),
        Capability::StepExport => Ok(matches!(
            k.export_step(&[b]),
            Err(KernelError::Unsupported(_))
        )),
        Capability::StepImport => Ok(matches!(
            k.import_step(NOT_STEP),
            Err(KernelError::Unsupported(_))
        )),
        Capability::EdgeIdentity => {
            let mesh = k
                .tessellate(b, Quality::display_default())
                .map_err(|e| format!("the probe's own box could not be tessellated: {e}"))?;
            // A mesh with no wireframe at all cannot answer the question, and
            // is a mesh defect that `check_mesh` and the edge-identity check
            // report against the method that owns them.
            if mesh.line_count() == 0 {
                return Err("the probe's box tessellated to no wireframe".to_string());
            }
            Ok(mesh.edge_of_line(0).is_none())
        }
    }
}

/// The volume these triangles enclose, by the divergence theorem.
///
/// Positive when the mesh winds counter-clockwise seen from the outside, which
/// is the convention [`Mesh`] states — so the sign of this number is the
/// orientation check, and its magnitude is the geometry one. It is the
/// cheapest question that tells modelling from bookkeeping: a bounding box has
/// a volume too, and it is not the same volume.
///
/// It assumes a closed mesh, which every check that calls it has already
/// asserted the well-formedness of.
fn enclosed_volume(mesh: &Mesh) -> f64 {
    let point = |i: u32| {
        let p = mesh.positions[i as usize];
        Vec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
    };
    let mut total = 0.0;
    for t in mesh.indices.as_chunks::<3>().0 {
        total += point(t[0]).dot(point(t[1]).cross(point(t[2])));
    }
    total / 6.0
}

/// Two overlapping axis-aligned boxes, whose union, difference and
/// intersection are arithmetic rather than opinion.
///
/// A 4-cube at the origin and a 2-cube whose own corner sits at the first's,
/// so they share exactly a 1×1×1 corner: 64, 8, and 1. Every number the
/// mandatory checks assert comes from those three.
struct Corners {
    big: Body,
    small: Body,
}

const BIG: f64 = 64.0;
const SMALL: f64 = 8.0;
const OVERLAP: f64 = 1.0;

fn corners<K: GeometryKernel>(k: &mut K) -> core::result::Result<Corners, String> {
    let big = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
    let small = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
    // Centred bodies, so moving the small one by half of each extent puts its
    // corner on the big one's: the overlap is the unit cube at (1.5, 1.5, 1.5).
    let small = k
        .transform(small, &Mat4::from_translation(Vec3::splat(2.0)))
        .map_err(|e| e.to_string())?;
    Ok(Corners { big, small })
}

/// What a body's mesh says its volume is, with the mesh checked first.
/// Sixteen points of an ellipse, counter-clockwise.
fn ellipse(a: f64, b: f64) -> Vec<(f64, f64)> {
    (0..16)
        .map(|i| (f64::from(i) / 16.0 * core::f64::consts::TAU).sin_cos())
        .map(|(sin, cos)| (a * cos, b * sin))
        .collect()
}

/// Half a disc: a round side and a straight one, with a corner at both ends.
fn half_disc(radius: f64, up: f64) -> Profile {
    let round = (0..12).map(|i| f64::from(i) / 12.0);
    let place = |t: f64| (t * core::f64::consts::PI).sin_cos();
    Profile::Outline {
        vertices: round
            .clone()
            .map(place)
            .chain([(0.0, -1.0)])
            .map(|(sin, cos)| (radius * cos, up + radius * sin))
            .collect(),
        along: round.chain([0.0]).collect(),
    }
}

/// A block of 20 by 10 by 5, half as long from there up, and half a disc sunk
/// three into the top of it.
fn stepped() -> Vec<Vec<(Profile, SketchPlane)>> {
    let straight = |vertices: Vec<(f64, f64)>| Profile::Outline {
        along: vec![0.0; vertices.len()],
        vertices,
    };
    let block = straight(vec![
        (0.0, 0.0),
        (10.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]);
    let tower = straight(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    let Profile::Outline { vertices, along } = half_disc(2.0, 5.0) else {
        return Vec::new();
    };
    // The other way round. What was so far from one corner is what is left to
    // the next.
    let other_way = |i: usize| (vertices.len() - i) % vertices.len();
    let sunk = Profile::Outline {
        vertices: (0..vertices.len())
            .map(|i| vertices[other_way(i)])
            .map(|(u, v)| (u + 5.0, v))
            .collect(),
        along: (0..along.len())
            .map(|i| along[other_way(i)])
            .map(|a| if a == 0.0 { 0.0 } else { 1.0 - a })
            .collect(),
    };
    let at = |z: f64| SketchPlane {
        origin: Vec3::new(0.0, 0.0, z),
        ..SketchPlane::default()
    };
    vec![
        vec![(block.clone(), at(0.0)), (block, at(5.0))],
        vec![(tower.clone(), at(5.0)), (tower, at(10.0))],
        vec![(sunk.clone(), at(7.0)), (sunk, at(10.0))],
    ]
}

fn volume_of<K: GeometryKernel>(
    k: &K,
    body: Body,
    quality: Quality,
) -> core::result::Result<f64, String> {
    let bounds = k.bounds(body).map_err(|e| e.to_string())?;
    let mesh = k
        .tessellate(body, quality)
        .map_err(|e| format!("tessellate: {e}"))?;
    check_mesh(&mesh, &bounds, quality.sag.max(1e-4) * 4.0)?;
    Ok(enclosed_volume(&mesh))
}

fn within(got: f64, expected: f64, fraction: f64) -> bool {
    (got - expected).abs() <= expected.abs() * fraction
}

/// The geometry half on its own, whatever the backend claims.
///
/// [`run`] decides from [`GeometryKernel::does_geometry`] whether to include
/// these, which is the right thing for a backend and the wrong thing for
/// testing the split itself. This is how the negative control in
/// `kernel-fake/tests/conformance.rs` works: it holds `FakeKernel` — the one
/// backend that says `false` — to the half it is excused from, and requires it
/// to *fail*. A tier nothing fails is a tier that excuses everybody.
pub fn geometry<K: GeometryKernel>(k: &mut K, tol: Tolerance, quality: Quality) -> Report {
    let mut checks = Vec::new();
    geometry_checks(k, tol, quality, &mut checks);
    Report {
        kernel: k.name(),
        checks,
        geometry: true,
    }
}

/// The half that only runs against a backend that says it does geometry.
///
/// Everything here is still true of *any* correct kernel — these are volumes a
/// child could compute — but none of it is true of a backend that answers with
/// bounding boxes, and that is the point. See the note at the top of the file.
fn geometry_checks<K: GeometryKernel>(
    k: &mut K,
    tol: Tolerance,
    quality: Quality,
    checks: &mut Vec<Check>,
) {
    check!(checks, "a box's mesh encloses the box's volume", {
        let size = Vec3::new(2.0, 4.0, 6.0);
        let b = k.create_box(size).map_err(|e| e.to_string())?;
        let got = volume_of(k, b, quality)?;
        // A box is planar, so its mesh is not an approximation of anything and
        // the only slack is `f32`'s. Anything looser here would let a mesh of
        // the *bounding* box through, which for a box is the same mesh — which
        // is why the checks below use shapes where it is not.
        require(
            within(got, 48.0, 1.0e-3),
            format!("a 2x4x6 box tessellated to a volume of {got}, not 48"),
        )
    });

    check!(
        checks,
        "a smooth profile is the curve and not the polygon",
        {
            if k.supports(Capability::SmoothProfile) {
                // The polygon through these points holds 2.6% less.
                let smooth = Profile::Smooth {
                    vertices: ellipse(6.0, 4.0),
                };
                let area = core::f64::consts::PI * 24.0;
                let body = k.extrude(&smooth, 5.0).map_err(|e| e.to_string())?;
                let volume = volume_of(k, body, quality)?;
                require(
                    within(volume, area * 5.0, 1.0e-2),
                    format!("an ellipse of {area} by 5 weighs {volume}"),
                )?;

                // And three of them, thicker in the middle: through all three, and
                // not a barrel between the first and the last.
                if k.supports(Capability::MultiSectionLoft) {
                    let sections = [(6.0, 4.0), (9.0, 6.0), (6.0, 4.0)];
                    let profiles = sections.map(|(a, b)| Profile::Smooth {
                        vertices: ellipse(a, b),
                    });
                    let planes = [0.0, 10.0, 20.0].map(|z| SketchPlane {
                        origin: Vec3::new(0.0, 0.0, z),
                        ..SketchPlane::default()
                    });
                    let body = k.loft(&profiles, &planes).map_err(|e| e.to_string())?;
                    let size = k.bounds(body).map_err(|e| e.to_string())?.size();
                    require(
                        within(size.x, 18.0, 1.0e-2)
                            && within(size.y, 12.0, 1.0e-2)
                            && within(size.z, 20.0, 1.0e-2),
                        format!("three ellipses, 18 by 12 at the widest, measure {size:?}"),
                    )?;
                    let volume = volume_of(k, body, quality)?;
                    require(volume > area * 20.0, format!("it weighs {volume}"))?;
                }
            }
            Ok(())
        }
    );

    check!(
        checks,
        "an outline is straight and round where it says, and a corner is one",
        {
            if k.supports(Capability::SmoothProfile) {
                let body = k
                    .extrude(&half_disc(5.0, 0.0), 4.0)
                    .map_err(|e| e.to_string())?;
                let (area, volume) = (core::f64::consts::PI * 12.5, volume_of(k, body, quality)?);
                require(
                    within(volume, area * 4.0, 1.0e-2),
                    format!("half a disc of {area} by 4 weighs {volume}"),
                )?;
                let size = k.bounds(body).map_err(|e| e.to_string())?.size();
                require(
                    within(size.x, 10.0, 1.0e-3) && within(size.y, 5.0, 1.0e-3),
                    format!("half a disc 10 across measures {size:?}"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "a solid with steps is one solid, and a hollow in it is empty",
        {
            if k.supports(Capability::SteppedLoft) {
                let body = k.stack(&stepped()).map_err(|e| e.to_string())?;
                let topology = k.topology(body).map_err(|e| e.to_string())?;
                require(
                    topology.solids == 1,
                    format!("it is {} solids", topology.solids),
                )?;
                let want = 1000.0 + 500.0 - core::f64::consts::PI * 2.0 * 3.0;
                let volume = volume_of(k, body, quality)?;
                require(
                    within(volume, want, 1.0e-2),
                    format!("it weighs {volume} and not {want}"),
                )?;
            }
            Ok(())
        }
    );

    check!(checks, "a reflected solid is still the right way out", {
        // A reflection turns every face over. A backend that maps the points
        // and stops there hands back a solid whose inside is outside: it draws
        // dark, and every boolean it is in is the wrong one. The sphere is here
        // for its curved face, the wedge because its reflection is not itself.
        let wedge = Profile::Polygon {
            vertices: vec![(1.0, 0.0), (5.0, 0.0), (1.0, 3.0)],
        };
        for (name, body) in [
            ("wedge", k.extrude(&wedge, 2.0).map_err(|e| e.to_string())?),
            ("sphere", k.create_sphere(2.0).map_err(|e| e.to_string())?),
        ] {
            let before = volume_of(k, body, quality)?;
            let there = k.bounds(body).map_err(|e| e.to_string())?;
            let turned = k
                .transform(body, &Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)))
                .map_err(|e| e.to_string())?;
            let after = volume_of(k, turned, quality)?;
            let here = k.bounds(turned).map_err(|e| e.to_string())?;
            require(
                before > 0.0 && within(after, before, 1.0e-2),
                format!("a {name} of volume {before} reflected to one of {after}"),
            )?;
            require(
                close(here.min.x, -there.max.x, 1.0e-2) && close(here.max.x, -there.min.x, 1.0e-2),
                format!("a {name} at {there:?} reflected in X to {here:?}"),
            )?;
        }
        Ok(())
    });

    check!(checks, "a curved body is oriented outwards", {
        // The sign is the assertion. A mesh wound the other way encloses minus
        // its own volume, which is what a sphere and a cylinder did here for
        // nine days while every other check in this file passed.
        //
        // The magnitude is asserted loosely and one-sidedly: a tessellation
        // whose vertices lie on the surface is inscribed, so it may fall short
        // of the true volume by its sag and must not exceed it by more than
        // rounding.
        for (name, body, exact) in [
            (
                "sphere",
                k.create_sphere(1.0).map_err(|e| e.to_string())?,
                4.0 * core::f64::consts::PI / 3.0,
            ),
            (
                "cylinder",
                k.create_cylinder(1.0, 2.0).map_err(|e| e.to_string())?,
                2.0 * core::f64::consts::PI,
            ),
        ] {
            let got = volume_of(k, body, quality)?;
            require(
                got > 0.0,
                format!(
                    "the {name}'s mesh encloses {got}, a negative volume: it is \
                     wound inside out, and every normal on it points at the \
                     body's centre"
                ),
            )?;
            require(
                got <= exact * 1.01 && got >= exact * 0.7,
                format!("the {name}'s mesh encloses {got}, and it should be near {exact}"),
            )?;
        }
        Ok(())
    });

    // The three below are the floor: no `Unsupported` is accepted, because a
    // kernel that cannot subtract one box from another is not a kernel, and
    // without them "decline everything" would pass this file.
    check!(checks, "a union of two boxes is both, counted once", {
        let c = corners(k)?;
        let u = k
            .boolean(BooleanOp::Union, c.big, c.small, tol)
            .map_err(|e| format!("a union of two boxes is mandatory, and this one {e}"))?;
        let got = volume_of(k, u, quality)?;
        require(
            within(got, BIG + SMALL - OVERLAP, 1.0e-3),
            format!(
                "the union encloses {got}, not {}. A result of {} would be the \
                 bounding box of the operands rather than their union",
                BIG + SMALL - OVERLAP,
                5.0 * 5.0 * 5.0
            ),
        )
    });

    check!(
        checks,
        "a difference removes exactly what the tool covers",
        {
            let c = corners(k)?;
            let d = k
                .boolean(BooleanOp::Difference, c.big, c.small, tol)
                .map_err(|e| format!("a difference of two boxes is mandatory, and this one {e}"))?;
            let got = volume_of(k, d, quality)?;
            require(
                within(got, BIG - OVERLAP, 1.0e-3),
                format!(
                    "the difference encloses {got}, not {}. A result of {BIG} would \
                 be a copy of the minuend, which is a boolean that ignored its \
                 second operand",
                    BIG - OVERLAP
                ),
            )
        }
    );

    check!(checks, "an intersection is only what both contain", {
        let c = corners(k)?;
        let i = k
            .boolean(BooleanOp::Intersection, c.big, c.small, tol)
            .map_err(|e| format!("an intersection of two boxes is mandatory, and this one {e}"))?;
        let got = volume_of(k, i, quality)?;
        require(
            within(got, OVERLAP, 1.0e-3),
            format!("the intersection encloses {got}, not {OVERLAP}"),
        )
    });

    check!(
        checks,
        "a box's boundary is six planes, each holding its own area at its own centre",
        {
            // The fixture a census can be read on. A box has no curved surface
            // at all, so `curved` is 0 and asserted rather than skipped: a
            // backend whose face ids do not partition the boundary leaves area
            // over here, and there is nowhere for it to go.
            let b = k
                .create_box(Vec3::new(2.0, 4.0, 6.0))
                .map_err(|e| e.to_string())?;
            let mesh = k
                .tessellate(b, quality)
                .map_err(|e| format!("tessellate: {e}"))?;
            let planes = [
                (Vec3::X, 1.0, 24.0),
                (Vec3::new(-1.0, 0.0, 0.0), 1.0, 24.0),
                (Vec3::Y, 2.0, 12.0),
                (Vec3::new(0.0, -1.0, 0.0), 2.0, 12.0),
                (Vec3::Z, 3.0, 8.0),
                (Vec3::new(0.0, 0.0, -1.0), 3.0, 8.0),
            ]
            .map(|(normal, offset, area)| GoldenPlane {
                normal,
                offset,
                area,
                // A box's face is centred on its own plane, so the centroid is
                // the normal scaled out to the plane.
                centroid: normal * offset,
            });
            check_census(&mesh, &planes, 0.0, &slack_for(6.0))
        }
    );

    check!(
        checks,
        "a drilled plate has the hole where it was asked for",
        {
            let Some(mesh) = drilled_plate(k, tol, quality, &Mat4::IDENTITY)? else {
                return Ok(());
            };
            let (planes, wall) = drilled_plate_golden(&Mat4::IDENTITY);
            check_census(&mesh, &planes, wall, &slack_for(2.0 * PLATE_HALF))
        }
    );

    check!(
        checks,
        "the same plate, off every axis, is still the same plate",
        {
            // The same fixture rotated 30 degrees about Z and 20 about X, so
            // that not one face of it is axis-aligned and not one coordinate
            // is a round number.
            //
            // Two different things are being asked. The first is about the
            // *census*: every number it computes — an area, a centre of area,
            // a distance from a plane — is supposed to be independent of the
            // frame it is measured in, and a check that only ever sees
            // axis-aligned fixtures cannot tell that from an implementation
            // that quietly assumes one. The second is about the *kernel*: a
            // rotation is exact on paper and is a matrix multiplication in
            // `f32` by the time it reaches the mesh, so this is where a
            // transform that is subtly not rigid shows up as a face that has
            // changed size.
            let m = Mat4::from_axis_angle(Vec3::Z, 0.5235987755982988, 1.0e-12)
                .mul(&Mat4::from_axis_angle(Vec3::X, 0.3490658503988659, 1.0e-12));
            let Some(mesh) = drilled_plate(k, tol, quality, &m)? else {
                return Ok(());
            };
            let (planes, wall) = drilled_plate_golden(&m);
            check_census(&mesh, &planes, wall, &slack_for(2.0 * PLATE_HALF))
        }
    );

    // -- Degenerate operands ------------------------------------------------
    //
    // Where B-rep kernels actually fail, and where until now this repository
    // tested only OpenCASCADE — `kernel-occt/tests/degenerate.rs` runs under
    // `make test-occt` and nowhere else, so the backend the browser actually
    // runs on had no degenerate coverage at all.
    //
    // Every one of these is declinable. What none of them may do is answer.

    check!(
        checks,
        "a difference by a tool that misses leaves the minuend whole",
        {
            // The case a user meets by dragging a drill off the edge of the
            // part. `TruckKernel` answered it with an empty body — `Ok`, no
            // faces, no bounds, no mesh — until 2026-09-05, because a
            // difference is an intersection against an inverted operand and
            // the library it delegates to answers "empty" whenever the two
            // boundaries never meet. That is right for an intersection and
            // exactly wrong here.
            //
            // Three separations, because they fail differently: wholly apart,
            // touching on a face, and touching at a single corner. The last
            // two are the ones a bounding-box test alone would call an overlap.
            for (what, offset) in [
                ("50 mm away", Vec3::new(50.0, 0.0, 0.0)),
                ("touching on a face", Vec3::new(2.0, 0.0, 0.0)),
                ("touching at a corner", Vec3::splat(2.0)),
            ] {
                let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
                let b = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
                let b = k
                    .transform(b, &Mat4::from_translation(offset))
                    .map_err(|e| e.to_string())?;
                let Ok(d) = k.boolean(BooleanOp::Difference, a, b, tol) else {
                    continue;
                };
                // Deliberately not tolerant of a tessellation failure. Where
                // the result is *meant* to be empty this suite accepts one;
                // here the result is the whole minuend, so a body that will
                // not mesh is the defect rather than an excuse for it.
                let got = volume_of(k, d, quality).map_err(|e| {
                    format!(
                        "a 2-cube minus an identical cube {what} gave a body \
                         that will not mesh ({e}). The tool removes nothing, \
                         so the answer is the cube — a result with no geometry \
                         in it is the part disappearing"
                    )
                })?;
                require(
                    within(got, 8.0, 1.0e-3),
                    format!(
                        "a 2-cube minus an identical cube {what} encloses \
                         {got}, not 8. The two share no volume, so nothing is \
                         removed"
                    ),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "an intersection of bodies that share no volume is empty or refused",
        {
            // The mirror of the check above, and the reason it is worth having
            // both: the same delegation that made the difference wrong makes
            // this one right, so a backend can pass this and fail that.
            for offset in [Vec3::new(50.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)] {
                let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
                let b = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
                let b = k
                    .transform(b, &Mat4::from_translation(offset))
                    .map_err(|e| e.to_string())?;
                let Ok(i) = k.boolean(BooleanOp::Intersection, a, b, tol) else {
                    continue;
                };
                // As with the self-difference check: a result that is meant to
                // be nothing is allowed not to mesh.
                if let Ok(got) = volume_of(k, i, quality) {
                    require(
                        got.abs() <= 8.0 * 1.0e-3,
                        format!(
                            "two 2-cubes that share no volume intersected to \
                             {got} of material"
                        ),
                    )?;
                }
            }
            Ok(())
        }
    );

    check!(checks, "a union of two separate bodies is both of them", {
        let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let b = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
        let b = k
            .transform(b, &Mat4::from_translation(Vec3::new(50.0, 0.0, 0.0)))
            .map_err(|e| e.to_string())?;
        let Ok(u) = k.boolean(BooleanOp::Union, a, b, tol) else {
            return Ok(());
        };
        let got = volume_of(k, u, quality)?;
        require(
            within(got, 16.0, 1.0e-3),
            format!(
                "the union of two separate 2-cubes encloses {got}, not 16. A \
                 result of 8 is one of them thrown away; the bounding box of \
                 the pair would be far larger than either"
            ),
        )
    });

    check!(
        checks,
        "a wall thin enough to be a sheet is still a solid",
        {
            // Ten thousand to one. A thickness this far below the other two
            // extents is where a tessellator that works in absolute units rather
            // than relative ones collapses the solid, and where a boolean's
            // tolerance can exceed the feature it is meant to resolve.
            let plate = k
                .create_box(Vec3::new(100.0, 100.0, 0.01))
                .map_err(|e| e.to_string())?;
            let got = volume_of(k, plate, quality)?;
            require(
                within(got, 100.0, 1.0e-3),
                format!("a 100 x 100 x 0.01 plate encloses {got}, not 100"),
            )
        }
    );

    // -- Operations that have to have happened ------------------------------
    //
    // The contract half already asks whether `extrude`, `revolve`, `sweep` and
    // `loft` answer with a body that has bounds and a mesh. That is worth
    // asking and it is not enough, and what it missed is worth writing down:
    // **every backend here reduced a `Profile` to a rectangle or a circle and
    // threw a polygon away**, substituting a 20 x 20 slab for whatever the user
    // had drawn, and both `fillet` and `chamfer` on the pure-Rust backend
    // returned a copy of the body. All of it passed, because a copy has bounds
    // and a slab has a mesh.
    //
    // So these weigh the answer against arithmetic, the same way the boolean
    // checks do. Arithmetic is what a placeholder cannot fake: the area of an
    // L is not the area of its bounding box, a cone is not a cylinder, and a
    // rounded cube weighs less than a cube.
    //
    // Every one of them is declinable — `Unsupported` from a backend that does
    // not do the operation is a conforming answer, and `TruckKernel` gives it
    // for three of them. What none of them may do is answer with the wrong
    // solid.

    check!(
        checks,
        "an extrusion is the profile it was given, in the place the contract says",
        {
            // The L is the case that matters: its area, 12, is neither its
            // bounding box's 16 nor anything a rectangle or a circle can stand
            // in for, so a backend that substitutes a primitive is caught by
            // the number rather than by the shape.
            let l_shape = Profile::Polygon {
                vertices: vec![
                    (0.0, 0.0),
                    (4.0, 0.0),
                    (4.0, 2.0),
                    (2.0, 2.0),
                    (2.0, 4.0),
                    (0.0, 4.0),
                ],
            };
            for (profile, distance, volume, size, what) in [
                (
                    Profile::Rectangle {
                        width: 6.0,
                        height: 4.0,
                    },
                    3.0,
                    72.0,
                    Vec3::new(6.0, 4.0, 3.0),
                    "6 x 4 by 3",
                ),
                (
                    Profile::Circle { radius: 5.0 },
                    4.0,
                    core::f64::consts::PI * 25.0 * 4.0,
                    Vec3::new(10.0, 10.0, 4.0),
                    "a disc of radius 5 by 4",
                ),
                (
                    l_shape,
                    3.0,
                    36.0,
                    Vec3::new(4.0, 4.0, 3.0),
                    "an L of area 12 by 3",
                ),
            ] {
                let body = match k.extrude(&profile, distance) {
                    Ok(body) => body,
                    Err(KernelError::Unsupported(_)) => continue,
                    Err(e) => return Err(format!("extruding {what} failed: {e}")),
                };
                let bounds = k.bounds(body).map_err(|e| e.to_string())?;
                // A curved profile is only as exact as its tessellation, so the
                // disc is held to a fiftieth where the straight ones are held
                // to a thousandth.
                let slack = if matches!(profile, Profile::Circle { .. }) {
                    2.0e-2
                } else {
                    1.0e-3
                };
                let got = volume_of(k, body, quality)?;
                require(
                    within(got, volume, slack),
                    format!("extruding {what} encloses {got}, not {volume}"),
                )?;
                let drawn = bounds.size();
                require(
                    (drawn - size).length() <= size.length() * slack,
                    format!("extruding {what} spans {drawn:?}, not {size:?}"),
                )?;
                // `+Z by distance` is what the trait says, so the solid sits on
                // the plane the profile was drawn on rather than straddling it.
                require(
                    close(bounds.min.z, 0.0, distance * 1.0e-3)
                        && close(bounds.max.z, distance, distance * 1.0e-3),
                    format!(
                        "extruding {what} put the solid between z = {} and z = {}, and the \
                         contract extrudes a profile on the XY plane along +Z",
                        bounds.min.z, bounds.max.z
                    ),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "a revolution is the profile turned about the axis it was given",
        {
            // The axis is deliberately *beside* the profile rather than through
            // it. A profile is centred on the origin, says the contract, so an
            // axis through the origin cuts it in half and a full turn sweeps
            // each half over the other: the result covers itself twice, which is
            // not a solid and not a thing to hold a kernel to. The first draft
            // of this check did exactly that, and asked for a sphere.
            //
            // Beside the axis, Pappus gives the answer exactly: a shape of area
            // A whose centroid is R from the axis sweeps 2 pi R A. A disc of
            // radius 2 turned about a line 5 away is a torus of 40 pi^2; a
            // 4 x 6 rectangle turned about a line 5 from its centre is a tube
            // with radii 7 and 3, which is 240 pi. Both are also the check that
            // the *axis* was read: ignore `axis_origin` and a torus becomes a
            // sphere.
            let turn = core::f64::consts::PI * 2.0;
            let pi = core::f64::consts::PI;
            for (profile, origin, volume, size, what) in [
                (
                    Profile::Circle { radius: 2.0 },
                    Vec3::new(5.0, 0.0, 0.0),
                    40.0 * pi * pi,
                    Vec3::new(14.0, 4.0, 14.0),
                    "a disc of radius 2 about a line 5 away",
                ),
                (
                    Profile::Rectangle {
                        width: 4.0,
                        height: 6.0,
                    },
                    Vec3::new(-5.0, 0.0, 0.0),
                    240.0 * pi,
                    Vec3::new(14.0, 6.0, 14.0),
                    "a 4 x 6 rectangle about a line 5 away",
                ),
                (
                    Profile::Polygon {
                        vertices: vec![(-2.0, -3.0), (2.0, -3.0), (2.0, 3.0), (-2.0, 3.0)],
                    },
                    Vec3::new(-5.0, 0.0, 0.0),
                    240.0 * pi,
                    Vec3::new(14.0, 6.0, 14.0),
                    "the same rectangle written as a polygon",
                ),
            ] {
                let body = match k.revolve(&profile, origin, Vec3::Y, turn) {
                    Ok(body) => body,
                    Err(KernelError::Unsupported(_)) => continue,
                    Err(e) => return Err(format!("revolving {what} failed: {e}")),
                };
                let got = volume_of(k, body, quality)?;
                require(
                    within(got, volume, 2.0e-2),
                    format!("revolving {what} encloses {got}, not {volume}"),
                )?;
                let drawn = k.bounds(body).map_err(|e| e.to_string())?.size();
                require(
                    (drawn - size).length() <= size.length() * 2.0e-2,
                    format!("revolving {what} spans {drawn:?}, not {size:?}"),
                )?;
            }
            Ok(())
        }
    );

    check!(checks, "a sweep is the profile carried along the path", {
        // A disc of radius 2 taken 10 along z is a cylinder: pi * 4 * 10. The
        // path is given, so unlike a revolution this needs nothing from the
        // contract about where a profile sits — and a backend that ignores the
        // path is caught by the length rather than by the volume alone.
        let path = [Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0)];
        for (profile, volume, size, what) in [
            (
                Profile::Circle { radius: 2.0 },
                core::f64::consts::PI * 4.0 * 10.0,
                Vec3::new(4.0, 4.0, 10.0),
                "a disc of radius 2",
            ),
            (
                Profile::Polygon {
                    vertices: vec![(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)],
                },
                40.0,
                Vec3::new(2.0, 2.0, 10.0),
                "a 2 x 2 square as a polygon",
            ),
        ] {
            let body = match k.sweep(&profile, &path) {
                Ok(body) => body,
                Err(KernelError::Unsupported(_)) => continue,
                Err(e) => return Err(format!("sweeping {what} failed: {e}")),
            };
            let got = volume_of(k, body, quality)?;
            require(
                within(got, volume, 2.0e-2),
                format!("sweeping {what} 10 along z encloses {got}, not {volume}"),
            )?;
            let drawn = k.bounds(body).map_err(|e| e.to_string())?.size();
            require(
                (drawn - size).length() <= size.length() * 2.0e-2,
                format!("sweeping {what} 10 along z spans {drawn:?}, not {size:?}"),
            )?;
        }
        Ok(())
    });

    check!(
        checks,
        "a loft is a cone between two circles, not a cylinder",
        {
            // Two discs, 10 and 5, twenty apart: a truncated cone, and
            // pi * h * (r1^2 + r1 r2 + r2^2) / 3 is 3665.19. A cylinder of either
            // radius is 6283 or 1571, so the shape of the answer is in the number —
            // which is the whole reason the radii differ.
            let profiles = [
                Profile::Circle { radius: 10.0 },
                Profile::Circle { radius: 5.0 },
            ];
            let planes = [
                crate::SketchPlane::default(),
                crate::SketchPlane {
                    origin: Vec3::new(0.0, 0.0, 20.0),
                    x_axis: Vec3::X,
                    y_axis: Vec3::Y,
                },
            ];
            let body = match k.loft(&profiles, &planes) {
                Ok(body) => body,
                Err(KernelError::Unsupported(_)) => return Ok(()),
                Err(e) => return Err(format!("lofting two discs failed: {e}")),
            };
            let want = core::f64::consts::PI * 20.0 * (100.0 + 50.0 + 25.0) / 3.0;
            let got = volume_of(k, body, quality)?;
            require(
                within(got, want, 3.0e-2),
                format!(
                    "a cone from a disc of 10 to a disc of 5, twenty apart, encloses {got}, not {want}"
                ),
            )?;
            let drawn = k.bounds(body).map_err(|e| e.to_string())?.size();
            let size = Vec3::new(20.0, 20.0, 20.0);
            require(
                (drawn - size).length() <= size.length() * 3.0e-2,
                format!("the cone spans {drawn:?}, not {size:?}"),
            )
        }
    );

    check!(
        checks,
        "a fillet takes material off, and a chamfer of the same size takes more",
        {
            // The check that a placeholder cannot pass: `fillet` and `chamfer`
            // returned a *copy of the body* on the pure-Rust backend, and every
            // check before this one — a new handle, an untouched original,
            // bounds that are not empty — passed on a copy.
            //
            // Rounding the twelve edges of a 10-cube at radius 1 removes
            // (1 - pi/4) of each corner's square, about 21 of 1000; cutting them
            // flat at the same setback removes half of it, about 48. So the
            // absolute numbers depend on how a kernel blends the eight
            // three-edge corners and the *order* does not: a chamfer takes more
            // than a fillet, and both take something. Neither may touch the
            // bounding box.
            let cube = k.create_box(Vec3::splat(10.0)).map_err(|e| e.to_string())?;
            let before = k.bounds(cube).map_err(|e| e.to_string())?;
            let plain = volume_of(k, cube, quality)?;

            let rounded = match k.fillet(cube, 1.0) {
                Ok(b) => Some(volume_of(k, b, quality).map(|v| (b, v))?),
                Err(KernelError::Unsupported(_)) => None,
                Err(e) => return Err(format!("filleting a 10-cube at radius 1 failed: {e}")),
            };
            let cut = match k.chamfer(cube, 1.0) {
                Ok(b) => Some(volume_of(k, b, quality).map(|v| (b, v))?),
                Err(KernelError::Unsupported(_)) => None,
                Err(e) => return Err(format!("chamfering a 10-cube at 1 failed: {e}")),
            };

            for (body, got, what) in [(rounded, "fillet"), (cut, "chamfer")]
                .into_iter()
                .filter_map(|(r, what)| r.map(|(b, v)| (b, v, what)))
            {
                require(
                    got < plain * (1.0 - 1.0e-3),
                    format!(
                        "a {what} of a 10-cube left {got} of the {plain} it started with, so it \
                         removed nothing — a copy of the body is not a {what}"
                    ),
                )?;
                require(
                    got > plain * 0.9,
                    format!("a {what} of a 10-cube at 1 left only {got} of {plain}"),
                )?;
                require(
                    boxes_close(&k.bounds(body).map_err(|e| e.to_string())?, &before, 1.0e-6),
                    format!("a {what} changed the bounding box of a 10-cube"),
                )?;
            }
            if let (Some((_, round)), Some((_, flat))) = (rounded, cut) {
                require(
                    flat < round,
                    format!(
                        "a chamfer left {flat} and a fillet left {round}: cutting a corner flat \
                         removes more than rounding it does, so one of them is not doing what it \
                         is named after"
                    ),
                )?;
            }
            Ok(())
        }
    );

    // -- Degenerate operands that overlap -----------------------------------
    //
    // Everything above is the *separable* half: operands that share no volume,
    // or share a boundary and nothing else. That half was written first because
    // a defect in it deletes a part, and it is not the half where a B-rep kernel
    // is hard. These five are the other side of that line — coplanar faces with
    // material behind both of them, tangency along a whole curve, a gap too
    // narrow to see, an operand that is not a solid at all, and a part far
    // enough from the origin for the mesh's own arithmetic to run out.
    //
    // Declining still conforms, and for these it is often the honest answer:
    // `TruckKernel` declines several and each decline is recorded rather than
    // excused. What no backend may do is answer with the wrong body, and what
    // none may do on a result that is *meant* to hold material is answer with
    // one that will not mesh.

    check!(
        checks,
        "two boxes overlapping with four pairs of faces in the same plane",
        {
            // The combination a boolean has to resolve rather than route
            // around: a 4-cube and a 4-cube offset two along x share a 2x4x4
            // slab of material, *and* their top, bottom, front and back faces
            // are pairwise coplanar, because the other two extents are equal.
            // Coplanar faces with volume behind both of them is where a kernel
            // has to decide which of two identical planes bounds the result.
            //
            // All three answers are arithmetic and none of them is a bounding
            // box: 64 + 64 - 32 for the union, the shared slab for the
            // intersection, and what is left of the first cube for the
            // difference — which is the same number as the intersection, so a
            // backend that returns one for the other passes only by luck and is
            // caught by the union.
            for (op, want, what) in [
                (BooleanOp::Union, 96.0, "64 + 64 less the 32 they share"),
                (
                    BooleanOp::Intersection,
                    32.0,
                    "the 2 x 4 x 4 slab they share",
                ),
                (
                    BooleanOp::Difference,
                    32.0,
                    "what is left of the first cube",
                ),
            ] {
                let a = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
                let b = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
                let b = k
                    .transform(b, &Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)))
                    .map_err(|e| e.to_string())?;
                let Ok(r) = k.boolean(op, a, b, tol) else {
                    continue;
                };
                // Every one of these three holds material, so a body that will
                // not mesh is the defect and not an excuse for one.
                let got = volume_of(k, r, quality).map_err(|e| {
                    format!("{op:?} of two cubes with coplanar faces gave a body that will not mesh ({e})")
                })?;
                require(
                    within(got, want, 1.0e-3),
                    format!("{op:?} encloses {got}, not {want} — {what}"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "a tool tangent to a face along a whole line, rather than crossing it",
        {
            // A cylinder of radius 5 whose axis stands 15 from the centre of a
            // 20-cube: its wall meets the plane x = 10 along a line 20 long,
            // and the two solids share no material at all. Tangency is the case
            // that produces a face of zero area, or an intersection curve a
            // kernel cannot parameterise, and `TruckKernel` was measured
            // declining exactly this on 2026-09-05.
            //
            // So a decline conforms. What does not is a union that has lost the
            // cylinder, or a difference that has eaten into the box along a
            // line where nothing was removed.
            let volume = 8000.0 + core::f64::consts::PI * 25.0 * 20.0;
            for (op, want, what) in [
                (BooleanOp::Union, volume, "the box and the whole cylinder"),
                (BooleanOp::Difference, 8000.0, "the box, untouched"),
            ] {
                let cube = k.create_box(Vec3::splat(20.0)).map_err(|e| e.to_string())?;
                let tool = k.create_cylinder(5.0, 20.0).map_err(|e| e.to_string())?;
                let tool = k
                    .transform(tool, &Mat4::from_translation(Vec3::new(15.0, 0.0, 0.0)))
                    .map_err(|e| e.to_string())?;
                let Ok(r) = k.boolean(op, cube, tool, tol) else {
                    continue;
                };
                let got = volume_of(k, r, quality).map_err(|e| {
                    format!("{op:?} with a tangent cylinder gave a body that will not mesh ({e})")
                })?;
                // Looser than the flat cases by design: the cylinder's volume
                // is only as exact as its tessellation, and a coarse display
                // quality under-reports a curved wall.
                require(
                    within(got, want, 2.0e-2),
                    format!("{op:?} with a tangent cylinder encloses {got}, not {want} — {what}"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "faces a thousandth of a degree away from coincident",
        {
            // Two 4-cubes abutting on the plane x = 2, the second turned
            // 0.001 degrees about its own centre first. The two faces that were
            // coincident now meet in a wedge: one corner crosses into the first
            // cube by 2 * theta = 3.5e-5, the other pulls away by as much. That
            // is three hundred times the document's linear tolerance and a
            // thousand times less than anything a user can see, which is the
            // definition of a sliver — and a sliver is what a boolean turns
            // into a zero-area face, a self-intersecting result, or a crash.
            //
            // The material involved is 1.4e-4, so the arithmetic is the same as
            // for the clean case to well within the tolerance asserted: what is
            // being checked is that the *near*-coincident case answers like the
            // coincident one instead of falling over.
            let theta = 0.001_f64.to_radians();
            let spin = Mat4::from_axis_angle(Vec3::Z, theta, tol.linear);
            let out = Mat4::from_translation(Vec3::new(4.0, 0.0, 0.0));
            for (op, want, what) in [
                (BooleanOp::Union, 128.0, "both cubes"),
                (BooleanOp::Difference, 64.0, "the first cube, less a sliver"),
            ] {
                let a = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
                let b = k.create_box(Vec3::splat(4.0)).map_err(|e| e.to_string())?;
                let b = k.transform(b, &out.mul(&spin)).map_err(|e| e.to_string())?;
                let Ok(r) = k.boolean(op, a, b, tol) else {
                    continue;
                };
                let got = volume_of(k, r, quality).map_err(|e| {
                    format!(
                        "{op:?} across a sliver gave a body that will not mesh ({e}) — the                          answer is {want}, so there is nothing here that is meant to be empty"
                    )
                })?;
                require(
                    within(got, want, 1.0e-3),
                    format!("{op:?} across a sliver encloses {got}, not {want} — {what}"),
                )?;
            }
            Ok(())
        }
    );

    check!(
        checks,
        "a profile that crosses itself is refused, or makes something that can be drawn",
        {
            // A bowtie: the outline crosses itself in the middle, so "inside"
            // is not a thing the profile defines. Refusing is the better answer
            // and what both backends now do, through `Profile::validate` — one
            // rule, in the seam, rather than each backend's sweeper deciding for
            // itself. What this forbids is the third outcome, an `Ok` carrying a
            // body that cannot be measured or drawn, which is how a modeller
            // ends up with a node in the Outliner and nothing in the viewport.
            // Before 2026-09-14 the pure-Rust backend answered this with a
            // 20 x 20 x 1 slab enclosing 400 — a hundred times the profile's own
            // bounding prism — and that is what found all of this.
            //
            // The bound is the profile's own bounding prism, 2 x 2 x 1: whatever
            // a backend decides the inside is, it cannot be more material than
            // that.
            let bowtie = Profile::Polygon {
                vertices: vec![(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)],
            };
            match k.extrude(&bowtie, 1.0) {
                Err(_) => Ok(()),
                Ok(b) => {
                    let got = volume_of(k, b, quality).map_err(|e| {
                        format!(
                            "a self-intersecting profile extruded into a body that cannot be                              measured or drawn ({e}); refusing it would have been an answer"
                        )
                    })?;
                    require(
                        got > 0.0 && got <= 4.0 + 4.0 * 1.0e-3,
                        format!(
                            "a bowtie 2 x 2 extruded 1 encloses {got}, and its own bounding                              prism is 4"
                        ),
                    )
                }
            }
        }
    );

    check!(
        checks,
        "a part a kilometre from the origin still measures, and its mesh says how much that costs",
        {
            // A millimetre document with a part a kilometre out — a building, a
            // survey, a machine placed in a site plan. The kernel's own numbers
            // are `f64` and have no trouble with it; `Mesh::positions` are
            // `f32` and **absolute**, so the mesh of a small part out there is
            // quantised to the spacing of an `f32` at that distance, which is
            // `1e6 * f32::EPSILON` — about 0.12 mm.
            //
            // This check does not pretend that is zero. It states it: the
            // kernel's bounds must be exact, the body must still mesh, and the
            // mesh must land within a few multiples of that spacing.
            //
            // It stops at a kilometre because that is as far as a *backend* can
            // be held responsible for. Beyond it the limit is this crate's own
            // `Mesh`, and it was measured on 2026-09-14 with OpenCASCADE, which
            // has the geometry exactly right in `f64` at every distance:
            //
            //     1.2e6 (1 km)     drawn 0.016 mm from where it is, volume exact
            //     8.4e6 (8 km)     drawn 0.2 mm off
            //     1.7e7 (17 km)    drawn 0.6 mm off
            //     3.4e7 (34 km)    **volume 0** — the spacing is 4 mm and the
            //                      cube is 2 mm, so both of its faces land on
            //                      one grid line and the part is drawn as
            //                      nothing at all
            //
            // A part that vanishes from the viewport while the kernel still
            // holds it is the failure this check is pointed at; at a kilometre
            // every backend must be well clear of it.
            // Not a round number, and that is the point. The first draft of this
            // check put the cube at exactly 1e6 and it passed with the volume
            // *exact*: an integer is representable in an `f32` up to 2^24, so
            // every corner landed on a grid point and nothing was lost. A
            // fixture that cannot fail is not one. This distance and this
            // offset put every corner between two representable values.
            const FAR: f64 = 1_234_567.891;
            let spacing = FAR * f64::from(f32::EPSILON);
            let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            let a = k
                .transform(a, &Mat4::from_translation(Vec3::new(FAR, 0.0, 0.0)))
                .map_err(|e| e.to_string())?;

            let bounds = k.bounds(a).map_err(|e| e.to_string())?;
            let wanted = Aabb::new(
                Vec3::new(FAR - 1.0, -1.0, -1.0),
                Vec3::new(FAR + 1.0, 1.0, 1.0),
            );
            // The kernel's own arithmetic is `f64` and a million is nothing to
            // it, so this half is asserted tightly.
            require(
                boxes_close(&bounds, &wanted, 1.0e-6),
                format!(
                    "the kernel puts a 2 mm cube a kilometre out at {bounds:?}, not {wanted:?};                      these are `f64` and the distance is nothing to them"
                ),
            )?;

            let mesh = k
                .tessellate(a, quality)
                .map_err(|e| format!("a body a kilometre from the origin will not mesh: {e}"))?;
            check_mesh(&mesh, &bounds, spacing * 4.0)?;
            let (mut lo, mut hi) = (Vec3::splat(f64::MAX), Vec3::splat(f64::MIN));
            for p in &mesh.positions {
                let v = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                lo = Vec3::new(lo.x.min(v.x), lo.y.min(v.y), lo.z.min(v.z));
                hi = Vec3::new(hi.x.max(v.x), hi.y.max(v.y), hi.z.max(v.z));
            }
            let drawn = Aabb::new(lo, hi);
            require(
                boxes_close(&drawn, &bounds, spacing * 4.0),
                format!(
                    "the mesh of a 2 mm cube a kilometre out spans {drawn:?} where the body is                      {bounds:?}; an `f32` there is spaced {spacing} apart, and this is more than                      four of those"
                ),
            )?;
            // A cube 2 mm on a side, with every vertex quantised to 0.12 mm,
            // cannot weigh 8 to better than about a fifth. The number is the
            // finding; what would make this fail is a collapse, which weighs
            // nothing at all.
            let got = enclosed_volume(&mesh);
            require(
                within(got, 8.0, 0.25),
                format!(
                    "the mesh of a 2 mm cube a kilometre out encloses {got}, and 8 quantised to                      {spacing} is still within a fifth of 8 — a number near zero is the cube                      collapsing"
                ),
            )
        }
    );

    check!(
        checks,
        "a difference of a body with a copy of itself is empty or refused",
        {
            // There is no empty `Body` in this contract, so a kernel is
            // entitled to refuse this outright — and a kernel that answers has
            // said something about nothing, which had better weigh nothing.
            let a = k.create_box(Vec3::splat(2.0)).map_err(|e| e.to_string())?;
            let b = k.copy(a).map_err(|e| e.to_string())?;
            match k.boolean(BooleanOp::Difference, a, b, tol) {
                Err(_) => Ok(()),
                Ok(d) => match volume_of(k, d, quality) {
                    // An empty result may not tessellate at all, which is not a
                    // failure of this check.
                    Err(_) => Ok(()),
                    Ok(got) => require(
                        got.abs() <= SMALL * 1.0e-3,
                        format!(
                            "subtracting a body from itself left {got} of \
                             material behind"
                        ),
                    ),
                },
            }
        }
    );
}

/// Prose, and not a STEP file by any reading. Used in both directions of the
/// STEP checks so that "not supported" and "not a STEP file" can be told
/// apart.
const NOT_STEP: &[u8] = b"this is not a STEP file, and never was one";

// ---------------------------------------------------------------------------
// The golden census: comparing a result face by face, not weighing it
// ---------------------------------------------------------------------------
//
// The geometry half above weighs a body: it asks how much material a mesh
// encloses. That catches a bounding box pretending to be a boolean, which is
// what it was written for, and it is blind to everything that does not change
// a volume. A hole drilled 8 mm from where it was asked for encloses exactly
// the volume of a hole drilled in the right place.
//
// What follows compares the boundary instead. Three things are asserted about
// it, and each is chosen because it is true of *any* correct kernel:
//
//   - **Every face id names one connected region of the surface.** A face is
//     one region. An id spanning two means two faces share it, and since
//     `face_of_triangle` is what a selection and a per-face fillet are stored
//     against, a click on one of them lands on the other.
//   - **The material in each plane of the boundary, and where its centre of
//     area is.** Not per face: which planar faces a kernel splits a coplanar
//     region into is its own business — a union may leave an L-shaped side as
//     one face or as two, and both are correct — so faces are summed into the
//     plane they lie in first. The area and the area-weighted centroid of a
//     plane's material are then arithmetic, and no partition changes them.
//   - **The total area that is not planar.** A cylindrical wall may be one
//     face or four; its area is 2*pi*r*h either way.
//
// The centroid is the half that volume cannot reach, and it is why this is
// worth its length: it is what says the hole is *where it was asked for*.

/// Union-find over triangle indices, for counting a face's connected regions.
struct Dsu(Vec<usize>);

impl Dsu {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a] = b;
        }
    }
}

/// Coincident vertices, as clusters of position indices.
///
/// A tessellator is free to emit a shared corner once or once per face, so
/// "these two triangles touch" cannot be read off the index buffer. Positions
/// decide it instead.
///
/// The method is a sort and a split on gaps, once per axis: everything starts
/// in one bucket, and a bucket is cut wherever consecutive coordinates differ
/// by more than `tol`. That chains — three points at 0, `tol` and `2*tol` come
/// out as one cluster — so it can **over**-merge, and cannot under-merge: two
/// points within `tol` of each other are always in the same cluster.
///
/// Over-merging is the safe direction and is why it is worth having a method
/// with a known bias rather than an exact one. Merging too much can make a
/// face that really is in two pieces look connected — a missed defect. Merging
/// too little would make a connected face look broken, which is a conformance
/// suite failing a correct kernel, and the more expensive mistake by far.
fn weld_clusters(positions: &[[f32; 3]], tol: f64) -> Vec<usize> {
    let n = positions.len();
    let coord = |i: usize, ax: usize| f64::from(positions[i][ax]);

    let mut buckets: Vec<Vec<usize>> = vec![(0..n).collect()];
    for ax in 0..3 {
        let mut next: Vec<Vec<usize>> = Vec::new();
        for mut bucket in buckets {
            bucket.sort_unstable_by(|&i, &j| {
                coord(i, ax)
                    .partial_cmp(&coord(j, ax))
                    .unwrap_or(core::cmp::Ordering::Equal)
            });
            let mut run: Vec<usize> = Vec::new();
            for i in bucket {
                if let Some(&last) = run.last()
                    && coord(i, ax) - coord(last, ax) > tol
                {
                    next.push(core::mem::take(&mut run));
                }
                run.push(i);
            }
            if !run.is_empty() {
                next.push(run);
            }
        }
        buckets = next;
    }

    let mut cluster = vec![0usize; n];
    for (c, bucket) in buckets.iter().enumerate() {
        for &i in bucket {
            cluster[i] = c;
        }
    }
    cluster
}

/// One face id's worth of a tessellation, reduced to what is true of the
/// *face* rather than of the mesh that happens to represent it.
struct Face {
    id: u32,
    area: f64,
    /// Area-weighted mean of the triangle normals, normalised. `None` when the
    /// face curves far enough that they cancel — a whole cylinder in one face
    /// — which is a face no plane describes, and is treated as one.
    normal: Option<Vec3>,
    /// Centre of area.
    centroid: Vec3,
    /// How far the furthest of the face's vertices lies from the plane through
    /// `centroid` with normal `normal`.
    ///
    /// A distance, deliberately, and not an angle between normals: a
    /// constrained triangulation leaves slivers along a trimming curve, a
    /// sliver's normal is numerical noise, and its distance from the plane is
    /// not. Planarity tested by normals fails on the one fixture that matters
    /// here — the face with a hole in it.
    flatness: f64,
    /// How many connected regions of surface carry this id. One, in a correct
    /// kernel.
    regions: usize,
}

/// Every face of a mesh, by [`Mesh::face_of_triangle`].
fn census(mesh: &Mesh, weld: f64) -> Vec<Face> {
    let cluster = weld_clusters(&mesh.positions, weld);
    let point = |i: u32| {
        let p = mesh.positions[i as usize];
        Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
    };

    let mut ids: Vec<u32> = mesh.face_of_triangle.clone();
    ids.sort_unstable();
    ids.dedup();

    let mut faces = Vec::with_capacity(ids.len());
    for id in ids {
        let tris: Vec<usize> = (0..mesh.triangle_count())
            .filter(|&t| mesh.face_of_triangle[t] == id)
            .collect();

        let mut area = 0.0;
        let mut normal_sum = Vec3::ZERO;
        let mut centroid_sum = Vec3::ZERO;
        for &t in &tris {
            let a = point(mesh.indices[3 * t]);
            let b = point(mesh.indices[3 * t + 1]);
            let c = point(mesh.indices[3 * t + 2]);
            let cross = (b - a).cross(c - a);
            let tri_area = 0.5 * cross.length();
            area += tri_area;
            normal_sum = normal_sum + cross * 0.5;
            centroid_sum = centroid_sum + (a + b + c) * (tri_area / 3.0);
        }
        let centroid = if area > 0.0 {
            centroid_sum * (1.0 / area)
        } else {
            Vec3::ZERO
        };

        // Relative to the face's own area, so a sliver cannot decide this.
        let normal = normal_sum.normalize(area * 1.0e-6);
        let flatness = match normal {
            None => f64::INFINITY,
            Some(n) => tris
                .iter()
                .flat_map(|&t| (0..3).map(move |k| point(mesh.indices[3 * t + k])))
                .fold(0.0f64, |worst, v| worst.max((v - centroid).dot(n).abs())),
        };

        let mut dsu = Dsu::new(tris.len());
        let mut seen: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for (slot, &t) in tris.iter().enumerate() {
            for k in 0..3 {
                let c = cluster[mesh.indices[3 * t + k] as usize];
                match seen.entry(c) {
                    std::collections::hash_map::Entry::Occupied(e) => dsu.union(slot, *e.get()),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(slot);
                    }
                }
            }
        }
        let mut roots: Vec<usize> = (0..tris.len()).map(|s| dsu.find(s)).collect();
        roots.sort_unstable();
        roots.dedup();

        faces.push(Face {
            id,
            area,
            normal,
            centroid,
            flatness,
            regions: roots.len(),
        });
    }
    faces
}

/// A plane of a body's boundary, and what a fixture asserts about it.
///
/// `offset` is the signed distance from the origin along `normal`, so a plane
/// is named by where it is rather than by which face id happened to land on
/// it — face ids are a backend's own numbering and this suite never compares
/// them between kernels.
struct GoldenPlane {
    normal: Vec3,
    offset: f64,
    area: f64,
    centroid: Vec3,
}

/// How much a golden fixture is willing to be wrong by, and about what.
///
/// Three numbers rather than one because they answer to three different
/// things: `flat` to `f32` and to the sag a curved neighbour is allowed,
/// `area` to a tessellation being inscribed, and `centroid` to a position,
/// which is the number this whole census exists to assert and the one that has
/// no reason to drift at all.
struct Slack {
    /// Coincident within this, for connectivity.
    weld: f64,
    /// A vertex this far off its face's own plane is still on it.
    flat: f64,
    /// Relative, on the area in one plane.
    area: f64,
    /// Relative, on the *total* curved area, and one-sided: a tessellation
    /// whose vertices lie on the surface is inscribed, and a polygon inscribed
    /// in a circle is shorter than the circle. So a curved area may fall short
    /// by the sag and may not exceed by more than rounding, and this is the
    /// looser of the two directions. It is looser than `area` for the same
    /// reason: a wall's area is a perimeter times a height and loses the
    /// polygon's whole shortfall, where a face with a hole in it loses only
    /// the difference between two areas.
    curved: f64,
    /// Absolute, on a centre of area.
    centroid: f64,
}

/// A body's boundary against a fixture that names every plane of it.
///
/// `curved` is the total area of everything not lying in one of `planes` —
/// 2*pi*r*h for the wall of a hole, and zero for a body with no curved surface
/// at all, which is asserted rather than skipped.
fn check_census(
    mesh: &Mesh,
    planes: &[GoldenPlane],
    curved: f64,
    slack: &Slack,
) -> core::result::Result<(), String> {
    let faces = census(mesh, slack.weld);

    for f in &faces {
        require(
            f.regions == 1,
            format!(
                "face {} covers {} disconnected regions of the surface. A face \
                 is one region: two of them under one id means a click on \
                 either selects both, and a fillet asked for one rounds the \
                 other",
                f.id, f.regions
            ),
        )?;
    }

    // A face lies in a golden plane when it is flat, points the same way, and
    // sits at the same distance. All three, because two of them are satisfied
    // by the face on the opposite side of a plate.
    let mut claimed = vec![false; faces.len()];
    for plane in planes {
        let mut area = 0.0;
        let mut centroid_sum = Vec3::ZERO;
        for (i, f) in faces.iter().enumerate() {
            let Some(n) = f.normal else { continue };
            if f.flatness > slack.flat
                || n.dot(plane.normal) < 1.0 - 1.0e-6
                || (f.centroid.dot(plane.normal) - plane.offset).abs() > slack.flat
            {
                continue;
            }
            claimed[i] = true;
            area += f.area;
            centroid_sum = centroid_sum + f.centroid * f.area;
        }

        require(
            area > 0.0,
            format!(
                "nothing in this body lies in the plane {:?} at {}, where the \
                 fixture says {} of material is",
                plane.normal, plane.offset, plane.area
            ),
        )?;
        require(
            within(area, plane.area, slack.area),
            format!(
                "the plane {:?} at {} holds {area} of material, not {}",
                plane.normal, plane.offset, plane.area
            ),
        )?;

        let centroid = centroid_sum * (1.0 / area);
        let off = (centroid - plane.centroid).length();
        require(
            off <= slack.centroid,
            format!(
                "the material in the plane {:?} at {} has its centre of area \
                 at {:?}, and the fixture puts it at {:?} — {off} away. The \
                 area is right and the position is not, which is what a \
                 feature in the wrong place looks like",
                plane.normal, plane.offset, centroid, plane.centroid
            ),
        )?;
    }

    let unclaimed: f64 = faces
        .iter()
        .zip(&claimed)
        .filter(|&(_, &c)| !c)
        .map(|(f, _)| f.area)
        .sum();
    require(
        unclaimed <= curved * (1.0 + 1.0e-3) && unclaimed >= curved * (1.0 - slack.curved),
        format!(
            "{unclaimed} of this body's boundary lies in no plane the fixture \
             names, and it says there should be {curved}"
        ),
    )
}

/// The drilled-plate fixture: a 40x40x10 plate with a 6 mm drill through it at
/// x = 8, placed by `m`.
///
/// The same plate and drill `make freecad-check` weighs against
/// 16000 - pi*6^2*10 and that `w3d-kernel-truck`'s tessellation fingerprints
/// are recorded on, so a disagreement here is a disagreement with three other
/// checks at once.
///
/// **The hole is off-centre on purpose.** Centred, the plate's face has its
/// centre of area at the origin whether the hole is there or not, and the
/// assertion would be about nothing.
///
/// `Ok(None)` is a backend that declined the boolean, which it is entitled to
/// do — everything here that is not one of the three mandatory box fixtures is
/// declinable. It may not answer wrongly.
const PLATE_HALF: f64 = 20.0;
const PLATE_THICK: f64 = 10.0;
const DRILL_R: f64 = 6.0;
const DRILL_AT: f64 = 8.0;

fn drilled_plate<K: GeometryKernel>(
    k: &mut K,
    tol: Tolerance,
    quality: Quality,
    m: &Mat4,
) -> core::result::Result<Option<Mesh>, String> {
    let plate = k
        .create_box(Vec3::new(2.0 * PLATE_HALF, 2.0 * PLATE_HALF, PLATE_THICK))
        .map_err(|e| e.to_string())?;
    let drill = k
        .create_cylinder(DRILL_R, 2.0 * PLATE_THICK)
        .map_err(|e| e.to_string())?;
    let drill = k
        .transform(
            drill,
            &Mat4::from_translation(Vec3::new(DRILL_AT, 0.0, 0.0)),
        )
        .map_err(|e| e.to_string())?;
    let Ok(drilled) = k.boolean(BooleanOp::Difference, plate, drill, tol) else {
        return Ok(None);
    };
    // Placed *after* the boolean, so the rotated case exercises a transform of
    // a boolean's result rather than a boolean of transformed operands. The
    // second would be a different fixture and a weaker one: it would let a
    // backend that only works on axis-aligned input pass by doing the cut in
    // the frame it likes.
    let placed = k.transform(drilled, m).map_err(|e| e.to_string())?;
    let mesh = k
        .tessellate(placed, quality)
        .map_err(|e| format!("tessellate: {e}"))?;
    Ok(Some(mesh))
}

/// The six planes of the drilled plate under `m`, and the area of the wall,
/// which lies in none of them.
///
/// `m` must be rigid: areas are carried over unchanged, which is true of a
/// rotation and a translation and of nothing else.
fn drilled_plate_golden(m: &Mat4) -> ([GoldenPlane; 6], f64) {
    let face = 4.0 * PLATE_HALF * PLATE_HALF;
    let hole = core::f64::consts::PI * DRILL_R * DRILL_R;
    // The centre of area of a square with a disc taken out of it: the square's
    // first moment about the origin is zero, the disc's is its area times where
    // it sits, and what is left is the difference over the difference.
    let shift = -DRILL_AT * hole / (face - hole);
    let side = 2.0 * PLATE_HALF * PLATE_THICK;
    let z = PLATE_THICK / 2.0;

    let planes = [
        (Vec3::Z, z, face - hole, Vec3::new(shift, 0.0, z)),
        (
            Vec3::new(0.0, 0.0, -1.0),
            z,
            face - hole,
            Vec3::new(shift, 0.0, -z),
        ),
        (Vec3::X, PLATE_HALF, side, Vec3::new(PLATE_HALF, 0.0, 0.0)),
        (
            Vec3::new(-1.0, 0.0, 0.0),
            PLATE_HALF,
            side,
            Vec3::new(-PLATE_HALF, 0.0, 0.0),
        ),
        (Vec3::Y, PLATE_HALF, side, Vec3::new(0.0, PLATE_HALF, 0.0)),
        (
            Vec3::new(0.0, -1.0, 0.0),
            PLATE_HALF,
            side,
            Vec3::new(0.0, -PLATE_HALF, 0.0),
        ),
    ]
    .map(|(normal, _offset, area, centroid)| {
        // A normal is a direction and a centroid is a point, so they are
        // carried by the matrix differently — and the offset is recomputed from
        // the placed pair rather than carried at all, because a translation
        // changes a plane's distance from the origin while leaving its normal
        // alone. Deriving it is also the only version that stays right if `m`
        // ever gains a translation.
        let normal = m.transform_vector(normal);
        let centroid = m.transform_point(centroid);
        GoldenPlane {
            normal,
            offset: centroid.dot(normal),
            area,
            centroid,
        }
    });
    (planes, 2.0 * core::f64::consts::PI * DRILL_R * PLATE_THICK)
}

/// Slack proportional to the fixture, so one set of numbers describes a 6 mm
/// box and a 40 mm plate alike. `size` is the body's largest extent.
fn slack_for(size: f64) -> Slack {
    Slack {
        weld: size * 1.0e-5,
        // A planar face's vertices are off its own plane by `f32` rounding and
        // nothing else. The sag belongs to the curved faces and is deliberately
        // *not* in this number: a tolerance loose enough to admit a curved face
        // as flat would let the wall of a hole be counted as part of the plate.
        flat: size * 1.0e-4,
        // Measured rather than guessed, against `TruckKernel` at
        // `Quality::display_default()` on the drilled plate: the plane holding
        // the face with the hole in it came out 1.15e-4 over, the wall 1.8e-4
        // short, and the centre of area 0.001 from where the arithmetic puts
        // it. Every number below is that measurement with an order of
        // magnitude on it — loose enough that a finer or coarser tessellator
        // does not fail the suite, and tight enough that the defects these
        // exist to catch miss by a wide margin: a hole 0.3 mm out of place
        // moves the centroid past `centroid`, and a wall that is not there at
        // all misses `curved` by the whole of it.
        //
        // `OcctKernel`'s margins are **not** measured here. OCCT is not
        // installed in the environment this was written in, so what holds
        // these numbers against the other backend that does geometry is CI.
        area: 2.0e-3,
        curved: 2.0e-2,
        centroid: size * 5.0e-4,
    }
}

#[cfg(test)]
mod census_controls {
    //! Negative controls for the golden census.
    //!
    //! `make licences` runs its negative controls first because a checker that
    //! cannot fail is a checker that says yes, and the same argument applies
    //! with more force here: [`check_census`] passes against both backends in
    //! the tree, and that is equally consistent with it asserting nothing.
    //!
    //! So the census is run against a mesh built here, by hand, with no kernel
    //! anywhere — a 40x40x10 plate with a *square* hole through it, which
    //! exercises every path the real fixture does and whose every number is an
    //! integer. Then the same mesh is broken in the three specific ways the
    //! census claims to catch, and each break has to produce a failure.
    //!
    //! The second control is the one worth reading. It moves the hole and
    //! changes nothing else: the volume is identical, the bounding box is
    //! identical, the face count is identical, and every area in the census is
    //! identical. Only the centre of area moves. That is the defect this whole
    //! file was written for, and it is invisible to every other check in this
    //! suite.

    use super::*;

    const H: f64 = 20.0;
    const T: f64 = 10.0;
    const HOLE: f64 = 3.0;

    /// Two triangles, wound counter-clockwise seen from outside when `a`, `b`,
    /// `c`, `d` go round that way.
    fn quad(mesh: &mut Mesh, face: u32, corners: [[f64; 3]; 4]) {
        let base = mesh.positions.len() as u32;
        for c in corners {
            mesh.positions.push([c[0] as f32, c[1] as f32, c[2] as f32]);
            // Never read by the census, which takes its normals from the
            // triangles. Present so the mesh is well-formed.
            mesh.normals.push([0.0, 0.0, 0.0]);
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        mesh.face_of_triangle.push(face);
        mesh.face_of_triangle.push(face);
    }

    /// A 40x40x10 plate with a square hole of side `2 * HOLE` through it,
    /// centred at `(at, 0)`. Ten faces: two with the hole in them, four sides,
    /// and four walls.
    fn plate(at: f64) -> Mesh {
        let mut m = Mesh::default();
        let (lo, hi) = (at - HOLE, at + HOLE);
        let z = T / 2.0;

        // The face with the hole in it, top and bottom, as four rectangles
        // around the opening — one face id each, so the census has a face made
        // of pieces that are only connected through each other.
        for (id, sign) in [(0u32, 1.0), (1u32, -1.0)] {
            let s = sign * z;
            let rects = [
                [[-H, -H], [lo, -H], [lo, H], [-H, H]],
                [[hi, -H], [H, -H], [H, H], [hi, H]],
                [[lo, -H], [hi, -H], [hi, -HOLE], [lo, -HOLE]],
                [[lo, HOLE], [hi, HOLE], [hi, H], [lo, H]],
            ];
            for r in rects {
                let mut c = r.map(|p| [p[0], p[1], s]);
                if sign < 0.0 {
                    c.reverse();
                }
                quad(&mut m, id, c);
            }
        }

        // The four outer sides.
        quad(&mut m, 2, [[H, -H, -z], [H, H, -z], [H, H, z], [H, -H, z]]);
        quad(
            &mut m,
            3,
            [[-H, H, -z], [-H, -H, -z], [-H, -H, z], [-H, H, z]],
        );
        quad(&mut m, 4, [[H, H, -z], [-H, H, -z], [-H, H, z], [H, H, z]]);
        quad(
            &mut m,
            5,
            [[-H, -H, -z], [H, -H, -z], [H, -H, z], [-H, -H, z]],
        );

        // The four walls of the hole. Their outward normals point *into* the
        // hole, which is what puts them in planes no golden names.
        quad(
            &mut m,
            6,
            [
                [lo, -HOLE, -z],
                [lo, HOLE, -z],
                [lo, HOLE, z],
                [lo, -HOLE, z],
            ],
        );
        quad(
            &mut m,
            7,
            [
                [hi, HOLE, -z],
                [hi, -HOLE, -z],
                [hi, -HOLE, z],
                [hi, HOLE, z],
            ],
        );
        quad(
            &mut m,
            8,
            [
                [hi, -HOLE, -z],
                [lo, -HOLE, -z],
                [lo, -HOLE, z],
                [hi, -HOLE, z],
            ],
        );
        quad(
            &mut m,
            9,
            [[lo, HOLE, -z], [hi, HOLE, -z], [hi, HOLE, z], [lo, HOLE, z]],
        );
        m
    }

    /// The six planes of a plate whose hole is at `(at, 0)`, and the area of
    /// the walls that lie in none of them.
    fn golden(at: f64) -> ([GoldenPlane; 6], f64) {
        let face = 4.0 * H * H;
        let hole = 4.0 * HOLE * HOLE;
        let shift = -at * hole / (face - hole);
        let side = 2.0 * H * T;
        (
            [
                GoldenPlane {
                    normal: Vec3::Z,
                    offset: T / 2.0,
                    area: face - hole,
                    centroid: Vec3::new(shift, 0.0, T / 2.0),
                },
                GoldenPlane {
                    normal: Vec3::new(0.0, 0.0, -1.0),
                    offset: T / 2.0,
                    area: face - hole,
                    centroid: Vec3::new(shift, 0.0, -T / 2.0),
                },
                GoldenPlane {
                    normal: Vec3::X,
                    offset: H,
                    area: side,
                    centroid: Vec3::new(H, 0.0, 0.0),
                },
                GoldenPlane {
                    normal: Vec3::new(-1.0, 0.0, 0.0),
                    offset: H,
                    area: side,
                    centroid: Vec3::new(-H, 0.0, 0.0),
                },
                GoldenPlane {
                    normal: Vec3::Y,
                    offset: H,
                    area: side,
                    centroid: Vec3::new(0.0, H, 0.0),
                },
                GoldenPlane {
                    normal: Vec3::new(0.0, -1.0, 0.0),
                    offset: H,
                    area: side,
                    centroid: Vec3::new(0.0, -H, 0.0),
                },
            ],
            // Four walls, each `2 * HOLE` across and `T` deep.
            8.0 * HOLE * T,
        )
    }

    #[test]
    fn the_fixture_describes_the_plate_it_was_written_for() {
        let (planes, walls) = golden(8.0);
        check_census(&plate(8.0), &planes, walls, &slack_for(2.0 * H))
            .expect("the plate this fixture describes");
    }

    #[test]
    fn a_hole_in_the_wrong_place_keeps_every_area_and_is_caught_anyway() {
        // Same plate, hole moved 2 mm. Nothing an area, a volume, a bounding
        // box or a face count can see.
        let moved = plate(6.0);
        let (planes, walls) = golden(8.0);

        let err = check_census(&moved, &planes, walls, &slack_for(2.0 * H))
            .expect_err("a hole 2 mm from where the fixture puts it must fail");
        assert!(
            err.contains("centre of area"),
            "the hole moved and the census failed for some other reason: {err}"
        );

        // And the claim that nothing else moved, asserted rather than assumed:
        // the area is still exactly right, so the centroid is carrying this
        // failure on its own.
        let faces = census(&moved, 2.0 * H * 1.0e-5);
        let by_plane: f64 = faces.iter().take(2).map(|f| f.area).sum();
        assert!(
            (by_plane - 2.0 * (4.0 * H * H - 4.0 * HOLE * HOLE)).abs() < 1.0e-9,
            "the two faces with the hole in them hold {by_plane}, and moving a \
             hole does not change that"
        );
    }

    #[test]
    fn one_id_over_two_separate_patches_is_caught() {
        // The two opposite sides of the plate, given the same face id. They
        // are 40 mm apart and nothing joins them, so this is two faces wearing
        // one name — and a click on either would select both.
        let mut broken = plate(8.0);
        for f in &mut broken.face_of_triangle {
            if *f == 5 {
                *f = 4;
            }
        }
        let (planes, walls) = golden(8.0);
        let err = check_census(&broken, &planes, walls, &slack_for(2.0 * H))
            .expect_err("one id over two patches must fail");
        assert!(
            err.contains("disconnected regions"),
            "two patches under one id failed for some other reason: {err}"
        );
    }

    #[test]
    fn a_wall_that_is_not_there_is_caught() {
        // The hole's walls deleted: the plate still has a hole in the face it
        // is drilled through, and nothing lining it.
        let mut hollow = plate(8.0);
        let keep: Vec<bool> = hollow.face_of_triangle.iter().map(|&f| f < 6).collect();
        let mut i = 0;
        hollow.indices = hollow
            .indices
            .chunks(3)
            .zip(&keep)
            .filter(|&(_, &k)| k)
            .flat_map(|(t, _)| t.to_vec())
            .collect();
        hollow.face_of_triangle.retain(|_| {
            i += 1;
            keep[i - 1]
        });

        let (planes, walls) = golden(8.0);
        let err = check_census(&hollow, &planes, walls, &slack_for(2.0 * H))
            .expect_err("a hole with no wall must fail");
        assert!(
            err.contains("lies in no plane"),
            "a missing wall failed for some other reason: {err}"
        );
    }
}
