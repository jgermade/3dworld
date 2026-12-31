//! Where a group turns, which way, and how far it has.
//!
//! A joint belongs to a group and not to the parts either side of it: an upper
//! arm bends at the shoulder with everything hanging from it, and what hangs
//! from it is what the group holds.

use w3d_kernel::{Mat4, Vec3};

/// A point, the axes a limb turns about, and the angles it is at.
///
/// The axes are the ones at **rest**, before the pose, so that a pose is a
/// number that can be read, changed and put back to zero. What carries the
/// limb along — the group above it turning, the whole figure being moved —
/// moves the point and the rest axes and leaves the pose alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub at: Vec3,
    /// Two of the three axes at rest, square to each other and of length one.
    /// The third is `z` × `x`: written down it could disagree with them.
    pub x: Vec3,
    pub z: Vec3,
    /// Degrees about X, then Y, then Z, of the axes at rest.
    pub pose: Vec3,
    /// A hinge: it turns about X alone, from straight to this many degrees.
    pub folds: Option<f64>,
    /// How many degrees a hinge goes the other way from straight.
    pub back: f64,
}

impl Joint {
    pub const fn new(at: Vec3) -> Self {
        Self {
            at,
            x: Vec3::X,
            z: Vec3::Z,
            pose: Vec3::ZERO,
            folds: None,
            back: 0.0,
        }
    }

    /// Whether this is a joint at all: numbers, and two directions to turn
    /// about rather than one.
    pub fn is_sound(&self) -> bool {
        let numbers = [self.at, self.x, self.z, self.pose]
            .iter()
            .all(|v| v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
        let folds = self.folds.is_none_or(|f| f.is_finite() && f > 0.0);
        let back = self.back.is_finite() && self.back >= 0.0;
        numbers && folds && back && self.x.cross(self.z).length() > 0.0
    }

    /// Whether it is one that closes, as a finger does: from straight, one way.
    pub fn closes(&self) -> bool {
        self.folds.is_some() && self.back == 0.0
    }

    fn rest(&self) -> Mat4 {
        frame(self.x, self.z.cross(self.x), self.z)
    }

    /// The three axes as the limb has them now.
    pub fn axes(&self) -> [Vec3; 3] {
        let m = self.rest().mul(&rotation(self.pose));
        [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| m.transform_vector(axis))
    }

    /// This joint at another pose, and the turn about [`Joint::at`] that takes
    /// the limb there from where it is.
    /// A hinge goes as near to it as it can.
    pub fn posed(&self, pose: Vec3) -> (Self, Mat4) {
        let pose = self.folds.map_or(pose, |most| {
            Vec3::new(pose.x.clamp(-self.back, most), 0.0, 0.0)
        });
        let turn = self
            .rest()
            .mul(&rotation(pose))
            .mul(&transpose(&rotation(self.pose)))
            .mul(&transpose(&self.rest()));
        (Self { pose, ..*self }, turn)
    }

    /// This joint after its limb was turned by `turn` about [`Joint::at`], a
    /// rotation in the document's axes.
    #[must_use]
    pub fn turned(&self, turn: &Mat4) -> Self {
        let now = transpose(&self.rest())
            .mul(turn)
            .mul(&self.rest())
            .mul(&rotation(self.pose));
        Self {
            pose: angles(&now, self.pose),
            ..*self
        }
    }

    /// This joint carried along by `m`.
    ///
    /// A reflection leaves a left-handed set of axes, and those are not axes a
    /// turn can be given about. The one the mirror reversed is turned back
    /// round, and the pose with it, so that a mirrored elbow bends the way its
    /// original does and reads the same.
    #[must_use]
    pub fn carried(&self, m: &Mat4) -> Self {
        let rest = [self.x, self.z.cross(self.x), self.z];
        let moved = rest.map(|axis| m.transform_vector(axis));
        let [mut x, y, mut z] = moved;
        let mut pose = self.pose;
        if x.cross(y).dot(z) < 0.0 {
            let kept = |i: usize| moved[i].dot(rest[i]);
            // A hinge closes about X, whichever way it was reflected.
            if self.folds.is_some() || kept(0) <= kept(1) && kept(0) <= kept(2) {
                x = -x;
                pose = Vec3::new(pose.x, -pose.y, -pose.z);
            } else if kept(1) <= kept(2) {
                pose = Vec3::new(-pose.x, pose.y, -pose.z);
            } else {
                z = -z;
                pose = Vec3::new(-pose.x, -pose.y, pose.z);
            }
        }
        // A size changed on one axis only leans them; a joint's stay square.
        let square = z
            .normalize(0.0)
            .and_then(|z| Some((z, (x - z * z.dot(x)).normalize(0.0)?)));
        let (z, x) = square.unwrap_or((self.z, self.x));
        Self {
            at: m.transform_point(self.at),
            x,
            z,
            pose,
            folds: self.folds,
            back: self.back,
        }
    }
}

fn frame(x: Vec3, y: Vec3, z: Vec3) -> Mat4 {
    Mat4([
        [x.x, y.x, z.x, 0.0],
        [x.y, y.y, z.y, 0.0],
        [x.z, y.z, z.z, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

/// The inverse, of a rotation.
fn transpose(m: &Mat4) -> Mat4 {
    let mut out = *m;
    for i in 0..3 {
        for j in 0..3 {
            out.0[i][j] = m.0[j][i];
        }
    }
    out
}

fn rotation(degrees: Vec3) -> Mat4 {
    let about = |axis, angle: f64| Mat4::from_axis_angle(axis, angle.to_radians(), 0.0);
    about(Vec3::Z, degrees.z)
        .mul(&about(Vec3::Y, degrees.y))
        .mul(&about(Vec3::X, degrees.x))
}

/// The angles [`rotation`] makes `m` from, of the two sets there are the one
/// nearer to `near`: a ring dragged past a quarter turn must not come back
/// from the other side.
///
/// Z is taken first and X from what is left once Z is undone. Where Y is a
/// quarter turn the two are the same turn, any Z will do, and the X found
/// this way is the one that goes with it — so there is no angle at which this
/// has to be told how close is too close.
fn angles(m: &Mat4, near: Vec3) -> Vec3 {
    let r = &m.0;
    let z = r[1][0].atan2(r[0][0]);
    let (s, c) = z.sin_cos();
    let y = (-r[2][0]).atan2(c * r[0][0] + s * r[1][0]);
    let x = (s * r[0][2] - c * r[1][2]).atan2(c * r[1][1] - s * r[0][1]);
    let one = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
    let other = Vec3::new(one.x + 180.0, 180.0 - one.y, one.z + 180.0);
    let [one, other] = [one, other].map(|v| {
        let unwound = |a: f64, b: f64| a - 360.0 * ((a - b) / 360.0).round();
        Vec3::new(
            unwound(v.x, near.x),
            unwound(v.y, near.y),
            unwound(v.z, near.z),
        )
    });
    if (one - near).length() <= (other - near).length() {
        one
    } else {
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1.0e-9
    }

    fn elbow() -> Joint {
        Joint {
            pose: Vec3::new(-70.0, 12.0, 5.0),
            ..Joint::new(Vec3::new(20.0, 0.0, 98.0))
        }
    }

    #[test]
    fn a_hinge_goes_from_straight_to_shut_and_mirrored_shuts_the_same_way() {
        let finger = Joint {
            x: Vec3::Z,
            z: Vec3::X,
            folds: Some(100.0),
            ..Joint::new(Vec3::new(9.0, 0.0, 0.0))
        };
        assert_eq!(
            finger.posed(Vec3::new(140.0, 9.0, 0.0)).0.pose,
            Vec3::new(100.0, 0.0, 0.0)
        );
        assert_eq!(finger.posed(Vec3::new(-20.0, 0.0, 0.0)).0.pose, Vec3::ZERO);
        let (bent, turn) = finger.posed(Vec3::new(60.0, 0.0, 0.0));
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let (there, other) = finger.carried(&mirror).posed(Vec3::new(60.0, 0.0, 0.0));
        assert_eq!(there.pose, bent.pose);
        let tip = turn.transform_vector(Vec3::X);
        let flipped = other.transform_vector(-Vec3::X);
        assert!(
            close(mirror.transform_vector(tip), flipped),
            "{tip:?} {flipped:?}"
        );
    }

    #[test]
    fn a_pose_set_and_taken_back_is_no_turn_at_all() {
        let (bent, there) = elbow().posed(Vec3::new(-110.0, 0.0, 30.0));
        let (back, home) = bent.posed(elbow().pose);
        assert_eq!(back, elbow());
        let round = home.mul(&there);
        for v in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert!(close(round.transform_vector(v), v));
        }
    }

    #[test]
    fn a_turn_about_the_limbs_own_x_adds_to_x_and_to_nothing_else() {
        let joint = elbow();
        let mut turned = joint;
        for _ in 0..5 {
            let own = turned.axes()[0];
            turned = turned.turned(&Mat4::from_axis_angle(own, -30f64.to_radians(), 0.0));
        }
        // Past half a turn, and still counting the way it was going.
        assert!(close(turned.pose, joint.pose + Vec3::new(-150.0, 0.0, 0.0)));
    }

    #[test]
    fn a_quarter_turn_in_y_is_read_back_as_the_same_turn() {
        for y in [90.0, -90.0] {
            let joint = Joint::new(Vec3::ZERO);
            let turn = rotation(Vec3::new(25.0, y, 40.0));
            let read = rotation(joint.turned(&turn).pose);
            for v in [Vec3::X, Vec3::Y, Vec3::Z] {
                assert!(close(read.transform_vector(v), turn.transform_vector(v)));
            }
        }
    }

    #[test]
    fn a_limb_carried_along_keeps_its_pose_and_its_axes_go_with_it() {
        let turn = Mat4::from_axis_angle(Vec3::Z, 90f64.to_radians(), 0.0);
        let carried = elbow().carried(&turn);
        assert_eq!(carried.pose, elbow().pose);
        assert!(close(carried.at, Vec3::new(0.0, 20.0, 98.0)));
        for (after, before) in carried.axes().iter().zip(elbow().axes()) {
            assert!(close(*after, turn.transform_vector(before)));
        }
    }

    #[test]
    fn a_mirrored_joint_moves_as_the_mirror_image_does() {
        for flip in [
            Vec3::new(-1.0, 1.0, 1.0),
            Vec3::new(1.0, -1.0, 1.0),
            Vec3::new(1.0, 1.0, -1.0),
        ] {
            let mirror = Mat4::from_scale(flip);
            let (joint, twin) = (elbow(), elbow().carried(&mirror));
            // Straighten both: the twin's turn is the mirror of the original's.
            let (_, a) = joint.posed(Vec3::ZERO);
            let (_, b) = twin.posed(Vec3::ZERO);
            let expected = mirror.mul(&a).mul(&mirror);
            for v in [Vec3::X, Vec3::Y, Vec3::Z] {
                assert!(close(b.transform_vector(v), expected.transform_vector(v)));
            }
        }
        let across = elbow().carried(&Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)));
        assert_eq!(across.pose, Vec3::new(-70.0, -12.0, -5.0));
        assert_eq!(across.x, Vec3::X);
    }
}
