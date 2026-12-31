//! What is in a 3MF, as pieces to look at and measure against.
//!
//! Only what says where triangles are: objects, what they are put together
//! from, and where the build has them. One part can be in a file of its own
//! inside the archive, which is how slicers write them.

use crate::zip;
use std::collections::{BTreeMap, HashMap};
use w3d_core::kernel::{Mat4, Vec3};
use w3d_core::reference::Piece;

/// More things inside each other than anybody puts, and fewer than would
/// never end.
const DEEPEST: usize = 16;

type Key = (String, String);

#[derive(Default)]
struct Object {
    name: String,
    points: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    parts: Vec<(Key, Mat4)>,
}

/// The attributes of a tag, whatever stands before the colon in their names.
fn attributes(tag: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = tag;
    core::iter::from_fn(move || {
        let (name, after) = rest.split_once('=')?;
        let name = name.rsplit(char::is_whitespace).next()?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, left) = after[1..].split_once(quote)?;
        rest = left;
        Some((name.rsplit(':').next().unwrap_or(name), value))
    })
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attributes(tag).find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// Twelve numbers, three for where each axis goes and three for the origin.
fn placed(tag: &str) -> Result<Mat4, String> {
    let Some(text) = attribute(tag, "transform") else {
        return Ok(Mat4::from_translation(Vec3::ZERO));
    };
    let v: Vec<f64> = text
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [a, b, c, d, e, f, g, h, i, x, y, z] = v[..] else {
        return Err(format!("a place that is not twelve numbers: {text}"));
    };
    Ok(Mat4([
        [a, d, g, x],
        [b, e, h, y],
        [c, f, i, z],
        [0.0, 0.0, 0.0, 1.0],
    ]))
}

fn numbers<T: core::str::FromStr>(tag: &str, names: [&str; 3]) -> Result<[T; 3], String> {
    let mut found = [None, None, None];
    for (name, value) in attributes(tag) {
        if let Some(i) = names.iter().position(|n| *n == name) {
            found[i] = value.trim().parse().ok();
        }
    }
    match found {
        [Some(a), Some(b), Some(c)] => Ok([a, b, c]),
        _ => Err(format!("not a corner or a triangle: <{tag}>")),
    }
}

/// How many millimetres one of its units is.
fn scale(unit: Option<&str>) -> f64 {
    match unit {
        Some("micron") => 0.001,
        Some("centimeter") => 10.0,
        Some("inch") => 25.4,
        Some("foot") => 304.8,
        Some("meter") => 1000.0,
        _ => 1.0,
    }
}

/// Every piece of it that is not joined to another, in millimetres and where
/// the build has it.
pub fn read(bytes: &[u8]) -> Result<Vec<Piece>, String> {
    let files = zip::read_packed(bytes, |n| n.ends_with(".model")).map_err(|e| e.to_string())?;
    let mut objects: HashMap<Key, Object> = HashMap::new();
    let mut build: Vec<(Key, Mat4)> = Vec::new();
    let mut scales: BTreeMap<String, f64> = BTreeMap::new();
    for (file, text) in &files {
        let file = format!("/{}", file.trim_start_matches('/'));
        let text = core::str::from_utf8(text).map_err(|e| format!("{file}: {e}"))?;
        let mut now: Option<(Key, Object)> = None;
        // Each piece of this is one tag and the words after it.
        for tag in text.split('<').skip(1) {
            let tag = tag.split_once('>').map_or(tag, |(tag, _)| tag);
            let end = tag.find(|c: char| c.is_whitespace() || c == '/');
            let name = tag[..end.filter(|e| *e > 0).unwrap_or(tag.len())]
                .rsplit(':')
                .next();
            let here = |tag: &str| -> Option<Key> {
                let path = attribute(tag, "path").unwrap_or(&file);
                Some((path.to_owned(), attribute(tag, "objectid")?.to_owned()))
            };
            match (name, &mut now) {
                (Some("model"), _) => {
                    scales.insert(file.clone(), scale(attribute(tag, "unit")));
                }
                (Some("object"), _) => {
                    let id = attribute(tag, "id").unwrap_or_default().to_owned();
                    let object = Object {
                        name: attribute(tag, "name").unwrap_or_default().to_owned(),
                        ..Object::default()
                    };
                    objects.extend(now.replace(((file.clone(), id), object)));
                }
                (Some("vertex"), Some((_, o))) => {
                    let [x, y, z] = numbers::<f64>(tag, ["x", "y", "z"])?;
                    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                        return Err(format!("{file}: a corner that is nowhere"));
                    }
                    o.points.push(Vec3::new(x, y, z));
                }
                (Some("triangle"), Some((_, o))) => {
                    o.triangles.push(numbers(tag, ["v1", "v2", "v3"])?);
                }
                (Some("component"), Some((_, o))) => {
                    o.parts.extend(here(tag).zip(Some(placed(tag)?)));
                }
                (Some("item"), _) => build.extend(here(tag).zip(Some(placed(tag)?))),
                _ => {}
            }
        }
        objects.extend(now);
    }
    let mut pieces = Vec::new();
    let mut left: Vec<(Key, Mat4, usize)> = build.into_iter().map(|(k, m)| (k, m, 0)).collect();
    left.reverse();
    while let Some((key, place, deep)) = left.pop() {
        let Some(object) = objects.get(&key) else {
            return Err(format!("{} has no object {}", key.0, key.1));
        };
        if deep > DEEPEST {
            return Err(String::from("its objects are made of each other"));
        }
        for (part, within) in object.parts.iter().rev() {
            left.push((part.clone(), place.mul(within), deep + 1));
        }
        let corners = u32::try_from(object.points.len()).unwrap_or(u32::MAX);
        if object.triangles.iter().flatten().any(|i| *i >= corners) {
            return Err(format!("{} has a triangle with no corner", key.0));
        }
        if object.triangles.is_empty() {
            continue;
        }
        let each = scales.get(&key.0).copied().unwrap_or(1.0);
        let points = object.points.iter();
        let points = points.map(|p| place.transform_point(*p) * each).collect();
        pieces.extend(Piece::new(&object.name, points, object.triangles.clone()).split());
    }
    if pieces.is_empty() {
        return Err(String::from("there is nothing in it to look at"));
    }
    for (i, piece) in pieces.iter_mut().enumerate() {
        piece.name = match piece.name.trim() {
            "" => format!("piece {}", i + 1),
            name => format!("{name} · {}", i + 1),
        };
    }
    Ok(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLID: &str = r#"<vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/>
        <vertex x="0" y="1" z="0"/><vertex z="1" x="0" y="0" /></vertices><triangles>
        <triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
        <triangle v1="1" v2="2" v3="3"/><triangle v1="2" v2="0" v3="3" pid="1"/></triangles>"#;

    fn archive(files: &[(&str, String)]) -> Vec<u8> {
        let all = files.iter();
        let all = all.map(|(n, t)| ((*n).to_owned(), t.clone().into_bytes()));
        zip::write(&all.collect()).unwrap()
    }

    #[test]
    fn a_part_in_a_file_of_its_own_is_put_where_the_build_has_it() {
        let far = format!(
            r#"<?xml version="1.0"?><model unit="millimeter"><object id="7" name="toe"><mesh>{SOLID}</mesh></object></model>"#
        );
        let main = r#"<model unit="millimeter" xmlns:p="x"><resources><object id="2"><components>
            <component p:path="/3D/Objects/a.model" objectid="7" transform="1 0 0 0 1 0 0 0 1 10 0 0"/>
            <component p:path="/3D/Objects/a.model" objectid="7" transform="0 1 0 -1 0 0 0 0 1 0 0 0"/>
            </components></object></resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 5"/></build></model>"#;
        let bytes = archive(&[
            ("3D/3dmodel.model", main.into()),
            ("3D/Objects/a.model", far),
        ]);
        let pieces = read(&bytes).unwrap();
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].name, "toe · 1");
        assert_eq!(pieces[0].bounds().min, Vec3::new(10.0, 0.0, 5.0));
        // Turned a quarter: X went to Y, and Y to where X is less.
        assert_eq!(pieces[1].bounds().min, Vec3::new(-1.0, 0.0, 5.0));
        assert!((pieces[1].volume() - 1.0 / 6.0).abs() < 1.0e-12);
    }

    #[test]
    fn a_file_that_does_not_make_sense_is_refused() {
        let with = |object: &str| {
            let text = format!(
                r#"<model><resources>{object}</resources><build><item objectid="1"/></build></model>"#
            );
            read(&archive(&[("3D/3dmodel.model", text)])).unwrap_err()
        };
        let torn = SOLID.replace("v3=\"1\"", "v3=\"9\"");
        assert!(
            with(&format!(r#"<object id="1"><mesh>{torn}</mesh></object>"#)).contains("corner")
        );
        let itself =
            r#"<object id="1"><components><component objectid="1"/></components></object>"#;
        assert!(with(itself).contains("each other"));
        assert!(with(r#"<object id="3"/>"#).contains("no object"));
    }

    #[test]
    fn what_this_program_writes_is_read_back() {
        let mesh = w3d_core::kernel::Mesh {
            positions: vec![[0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0]],
            indices: vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3],
            ..Default::default()
        };
        let part = crate::three_mf::Part {
            name: "a".into(),
            color: None,
            mesh,
        };
        let packed = crate::three_mf::write(&[part], Some(w3d_core::Unit::Inch), false).unwrap();
        let pieces = read(&packed.bytes).unwrap();
        assert!((pieces[0].bounds().max.x - 50.8).abs() < 1.0e-9);
    }
}
