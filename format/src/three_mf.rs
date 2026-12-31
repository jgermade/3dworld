//! 3MF: the parts as a slicer takes them.
//!
//! A one-way door. It carries triangles, a unit, a name and a colour for each
//! part, and none of what made them, so nothing here makes a document of one.
//! What one holds can be read to look at and measure against: [`read`].

pub use crate::read_3mf::read;
use crate::zip;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use w3d_core::Unit;
use w3d_core::kernel::{Aabb, Mesh, Vec3};

pub struct Part {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub mesh: Mesh,
}

pub struct Packed {
    pub bytes: Vec<u8>,
    /// The parts whose triangles do not close, which a slicer has to guess at.
    pub open: Vec<String>,
}

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

fn escaped(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Not in any XML document, whatever a part is called.
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// One corner for each place, and triangles between them. A kernel meshes face
/// by face, so a corner on an edge comes once for each face that has it.
fn welded(mesh: &Mesh) -> (Vec<[f32; 3]>, Vec<[usize; 3]>) {
    let mut seen: HashMap<[u32; 3], usize> = HashMap::new();
    let mut corners = Vec::new();
    let which: Vec<usize> = mesh
        .positions
        .iter()
        .map(|p| {
            // `+ 0.0` so that the two zeros are one place.
            let p = p.map(|v| v + 0.0);
            *seen.entry(p.map(f32::to_bits)).or_insert_with(|| {
                corners.push(p);
                corners.len() - 1
            })
        })
        .collect();
    let triangles = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|i| which[i as usize]))
        .filter(|[a, b, c]| a != b && b != c && c != a)
        .collect();
    (corners, triangles)
}

/// Whether every side of every triangle is met by one going the other way.
fn closed(triangles: &[[usize; 3]]) -> bool {
    let mut sides: HashMap<(usize, usize), i32> = HashMap::new();
    for [a, b, c] in triangles {
        for (from, to) in [(*a, *b), (*b, *c), (*c, *a)] {
            *sides.entry((from.min(to), from.max(to))).or_default() +=
                if from < to { 1 } else { -1 };
        }
    }
    !triangles.is_empty() && sides.values().all(|&n| n == 0)
}

/// Whether a mesh has an inside and an outside, as it would be written.
pub fn closes(mesh: &Mesh) -> bool {
    closed(&welded(mesh).1)
}

/// Where each part goes to lie beside the others on a plate, `gap` apart and
/// standing on it.
fn laid_out(parts: &[Aabb], gap: f64) -> Vec<Vec3> {
    let area: f64 = parts
        .iter()
        .map(|b| (b.size().x + gap) * (b.size().y + gap))
        .sum();
    let widest = parts.iter().map(|b| b.size().x).fold(0.0, f64::max);
    // About square, which is what plates are.
    let across = (area * 1.2).sqrt().max(widest);
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| parts[b].size().y.total_cmp(&parts[a].size().y));
    let mut out = vec![Vec3::ZERO; parts.len()];
    let (mut x, mut y, mut deep) = (0.0, 0.0, 0.0_f64);
    for i in order {
        let (low, size) = (parts[i].min, parts[i].size());
        if x > 0.0 && x + size.x > across {
            (x, y, deep) = (0.0, y + deep + gap, 0.0);
        }
        out[i] = Vec3::new(x, y, 0.0) - low;
        x += size.x + gap;
        deep = deep.max(size.y);
    }
    out
}

/// `plate` lays the parts out to be printed; without it they are where they are
/// in the document.
pub fn write(parts: &[Part], unit: Option<Unit>, plate: bool) -> Result<Packed, zip::ZipError> {
    let unit = match unit {
        None | Some(Unit::Millimetre) => "millimeter",
        Some(Unit::Centimetre) => "centimeter",
        Some(Unit::Metre) => "meter",
        Some(Unit::Inch) => "inch",
        Some(Unit::Foot) => "foot",
    };
    let boxes: Vec<Aabb> = parts
        .iter()
        .map(|p| {
            let mut all = Aabb::EMPTY;
            for &[x, y, z] in &p.mesh.positions {
                all.expand(Vec3::new(f64::from(x), f64::from(y), f64::from(z)));
            }
            all
        })
        .collect();
    let largest = boxes
        .iter()
        .map(|b| b.size().x.max(b.size().y))
        .fold(0.0, f64::max);
    let places = if plate {
        laid_out(&boxes, largest / 15.0)
    } else {
        vec![Vec3::ZERO; parts.len()]
    };

    let mut open = Vec::new();
    let mut colors: Vec<[u8; 3]> = Vec::new();
    let (mut objects, mut items) = (String::new(), String::new());
    for (i, (part, at)) in parts.iter().zip(places).enumerate() {
        let color = part.color.unwrap_or([200, 204, 210]);
        let paint = colors.iter().position(|c| *c == color).unwrap_or_else(|| {
            colors.push(color);
            colors.len() - 1
        });
        let (corners, triangles) = welded(&part.mesh);
        if !closed(&triangles) {
            open.push(part.name.clone());
        }
        // 1 is the colours.
        let id = i + 2;
        let _ = write!(
            objects,
            "<object id=\"{id}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{paint}\"><mesh><vertices>",
            escaped(&part.name)
        );
        for [x, y, z] in corners {
            let _ = write!(objects, "<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>");
        }
        objects.push_str("</vertices><triangles>");
        for [a, b, c] in triangles {
            let _ = write!(objects, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
        }
        objects.push_str("</triangles></mesh></object>\n");
        let _ = writeln!(
            items,
            "<item objectid=\"{id}\" transform=\"1 0 0 0 1 0 0 0 1 {} {} {}\"/>",
            at.x, at.y, at.z
        );
    }
    let mut paints = String::new();
    for [r, g, b] in colors {
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let _ = write!(paints, "<base name=\"{hex}\" displaycolor=\"{hex}\"/>");
    }
    let model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <model unit=\"{unit}\" xml:lang=\"en-US\" xmlns=\"{CORE}\">\n\
         <resources><basematerials id=\"1\">{paints}</basematerials>\n{objects}</resources>\n\
         <build>\n{items}</build>\n</model>\n"
    );
    let entries = BTreeMap::from([
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#
                .to_vec(),
        ),
        (
            String::from("_rels/.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#
                .to_vec(),
        ),
        (String::from("3D/3dmodel.model"), model.into_bytes()),
    ]);
    Ok(Packed {
        bytes: zip::write(&entries)?,
        open,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tetrahedron with corners of its own for each face, as a kernel has.
    fn solid(name: &str, at: f32) -> Part {
        let p = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 4.0],
        ];
        let mut mesh = Mesh::default();
        for t in [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]] {
            for i in t {
                let [x, y, z]: [f32; 3] = p[i];
                mesh.indices.push(mesh.positions.len() as u32);
                mesh.positions.push([x + at, y, z + at]);
            }
        }
        Part {
            name: name.to_owned(),
            color: Some([255, 0, 16]),
            mesh,
        }
    }

    fn model(packed: &Packed) -> String {
        let entries = zip::read(&packed.bytes).unwrap();
        String::from_utf8(entries["3D/3dmodel.model"].clone()).unwrap()
    }

    #[test]
    fn a_part_keeps_its_name_its_colour_and_its_unit() {
        let packed = write(&[solid("arm \"l\" & <r>", 5.0)], Some(Unit::Inch), false).unwrap();
        let model = model(&packed);
        assert!(model.contains("unit=\"inch\""));
        assert!(model.contains("name=\"arm &quot;l&quot; &amp; &lt;r&gt;\""));
        assert!(model.contains("displaycolor=\"#FF0010\""));
        assert_eq!(model.matches("<vertex ").count(), 4, "corners are shared");
        assert_eq!(model.matches("<triangle ").count(), 4);
        assert!(packed.open.is_empty());
    }

    #[test]
    fn a_solid_with_a_hole_in_it_is_said_to_be_open() {
        let mut part = solid("torn", 0.0);
        part.mesh.indices.truncate(9);
        let packed = write(&[part, solid("whole", 0.0)], None, false).unwrap();
        assert_eq!(packed.open, ["torn"]);
    }

    #[test]
    fn parts_on_a_plate_stand_on_it_and_not_in_each_other() {
        let boxes: Vec<Aabb> = (1..9)
            .map(|i| {
                let mut b = Aabb::EMPTY;
                b.expand(Vec3::new(-3.0, 1.0, 7.0));
                b.expand(Vec3::new(f64::from(i), 2.0 * f64::from(i), 9.0));
                b
            })
            .collect();
        let at = laid_out(&boxes, 0.5);
        for (i, (b, m)) in boxes.iter().zip(&at).enumerate() {
            let (lo, hi) = (b.min + *m, b.max + *m);
            assert_eq!(lo.z, 0.0);
            for (c, n) in boxes.iter().zip(&at).skip(i + 1) {
                let (lo2, hi2) = (c.min + *n, c.max + *n);
                let apart = lo.x >= hi2.x + 0.4
                    || lo2.x >= hi.x + 0.4
                    || lo.y >= hi2.y + 0.4
                    || lo2.y >= hi.y + 0.4;
                assert!(apart, "{lo:?} {hi:?} {lo2:?} {hi2:?}");
            }
        }
    }
}
