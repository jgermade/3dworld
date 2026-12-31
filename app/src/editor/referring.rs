//! A model to work from: seen beside the document, never part of it, copied
//! piece by piece into solids, and what a solid is measured against.

use super::Editor;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use w3d_core::NodeId;
use w3d_core::kernel::{Aabb, Body, Capability, GeometryKernel, Mesh, Quality, Vec3};
use w3d_core::reference::{Apart, Piece, apart, banded};
use w3d_core::replica::{MEET, Outlines, Way, ways};
use w3d_format::three_mf::closes;

/// How finely copies are drawn and measured. A finer angle has five times the
/// triangles and is no nearer: the many small faces of a copy already turn little.
const TO_COPY: Quality = Quality::new(0.03, 1.0);

/// What a piece is to the renderer. No document has as many nodes.
pub const FIRST_PIECE: u32 = 1 << 30;

/// Less than this is what is left of an edit and not a part, in cubic
/// millimetres.
const SCRAP: f64 = 0.01;

pub struct Referring {
    /// No two that are opened have the same.
    pub which: u64,
    pub name: String,
    pub pieces: Vec<Referred>,
    pub chosen: Option<usize>,
    pub hovered: Option<usize>,
    /// Whether what has been measured is coloured by how far off it is.
    pub colored: bool,
    /// The pieces still to be copied.
    waiting: VecDeque<usize>,
    work: Option<Work>,
}

pub struct Referred {
    pub name: String,
    pub piece: Arc<Piece>,
    pub mesh: Mesh,
    /// Whether it is to be seen; until somebody says, while it has no copy.
    seen: Option<bool>,
    copy: Option<NodeId>,
    measured: Option<Measured>,
    /// Why it has no copy, when one was asked for.
    pub refused: Option<String>,
}

/// How far a solid is from the piece it is like, and the piece from it: what is
/// missing from one is only found from the other.
pub struct Measured {
    pub body: Body,
    pub off: Apart,
    pub missing: Apart,
    /// Whether it has an inside and an outside: what is printed must.
    pub closed: bool,
    /// The solid, in the bands of [`w3d_core::reference::BANDS`].
    pub bands: Vec<Mesh>,
}

impl Measured {
    pub fn mean(&self) -> f64 {
        self.off.mean.max(self.missing.mean)
    }

    pub fn most(&self) -> f64 {
        self.off.most.max(self.missing.most)
    }

    pub fn worst(&self) -> f64 {
        self.off.worst.max(self.missing.worst)
    }
}

enum News {
    /// What came of one way of copying it, by its place in the order.
    Tried(usize, Result<Box<Tried>, String>),
    Measured(Box<Measured>),
}

/// A copy that was made, and not in the document.
struct Tried {
    runs: Vec<Outlines>,
    mesh: Mesh,
    /// The furthest it is from the piece, or the piece from it.
    worst: f64,
    closed: bool,
}

impl Tried {
    /// One with a hole in it is no copy, however near it is.
    fn better(&self, than: &Self) -> bool {
        if self.closed == than.closed {
            self.worst < than.worst
        } else {
            self.closed
        }
    }
}

/// A piece of more triangles than this takes up to a minute for each way.
const LARGE: usize = 10_000;

/// A copy that is nowhere further off than this is taken there and then.
const GOOD: f64 = 0.1;

struct Work {
    piece: usize,
    doing: Doing,
    news: Receiver<News>,
    stop: Arc<AtomicBool>,
}

enum Doing {
    Copying {
        best: Option<Box<Tried>>,
        why: String,
        /// What was done before one that comes before it.
        waiting: BTreeMap<usize, Result<Box<Tried>, String>>,
        next: usize,
        /// How many are looked at for a better one, once there is one.
        look: usize,
    },
    Measuring,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Makes one copy of a piece in a kernel of its own, and measures it.
fn copy<K: GeometryKernel + Default>(
    piece: &Piece,
    way: &Way,
    quality: Quality,
) -> Result<Box<Tried>, String> {
    let runs = way.runs(piece);
    if runs.is_empty() {
        return Err(String::from("there is nothing to go by"));
    }
    let mut kernel = K::default();
    let body = kernel.stack(&runs).map_err(|e| e.to_string())?;
    let mesh = kernel
        .tessellate(body, quality)
        .map_err(|e| e.to_string())?;
    let solid = Piece::of_mesh(&mesh);
    let ways = [apart(&solid, piece), apart(piece, &solid)];
    let worst = ways
        .into_iter()
        .map(|a| a.map_or(f64::INFINITY, |a| a.worst))
        .fold(0.0, f64::max);
    let closed = closes(&mesh);
    Ok(Box::new(Tried {
        runs,
        mesh,
        worst,
        closed,
    }))
}

/// Tries every way of copying a piece, more than one at a time, and says how
/// many there are.
fn try_all<K: GeometryKernel + Default>(
    piece: &Arc<Piece>,
    quality: Quality,
    stop: &Arc<AtomicBool>,
    news: &Sender<News>,
) -> usize {
    let next = Arc::new(AtomicUsize::new(0));
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let mut all = ways(piece);
    if piece.triangles.len() > LARGE {
        // The likeliest: every one of the rest is minutes, to no end as a rule.
        all.truncate(all.len() / MEET.len());
    }
    let all = Arc::new(all);
    // One is left for the window.
    for _ in 0..cores.saturating_sub(1).clamp(1, 4) {
        let (piece, all, next) = (piece.clone(), all.clone(), next.clone());
        let (stop, news) = (stop.clone(), news.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(way) = all.get(i) else {
                    break;
                };
                // The file is anybody's: a piece nobody thought of loses this
                // way of copying it, and not what the window has in it.
                let tried = catch_unwind(AssertUnwindSafe(|| copy::<K>(&piece, way, quality)))
                    .unwrap_or_else(|_| Err(String::from("its outlines make no sense")));
                if news.send(News::Tried(i, tried)).is_err() {
                    break;
                }
            }
        });
    }
    all.len()
}

fn measure(piece: Arc<Piece>, mesh: Mesh, body: Body, news: Sender<News>) {
    std::thread::spawn(move || {
        let solid = Piece::of_mesh(&mesh);
        let (Some(off), Some(missing)) = (apart(&solid, &piece), apart(&piece, &solid)) else {
            return;
        };
        let bands = banded(&mesh, &piece);
        let all = Measured {
            body,
            off,
            missing,
            closed: closes(&mesh),
            bands,
        };
        let _ = news.send(News::Measured(Box::new(all)));
    });
}

impl Referred {
    pub fn is_put_away(&self) -> bool {
        self.seen == Some(false)
    }
}

impl Referring {
    /// The piece that is being copied or measured, and how many wait.
    pub fn busy(&self) -> Option<(usize, usize)> {
        self.work.as_ref().map(|w| (w.piece, self.waiting.len()))
    }
}

impl<K: GeometryKernel> Editor<K> {
    pub fn referring(&self) -> Option<&Referring> {
        self.referring.as_ref()
    }

    /// The solid that is like this piece, while there is one.
    pub fn copy_of(&self, piece: usize) -> Option<NodeId> {
        let copy = self.referring.as_ref()?.pieces.get(piece)?.copy?;
        self.doc.node(copy).ok().map(|_| copy)
    }

    /// How far off the solid that is like this piece is, as it is now.
    pub fn measured(&self, piece: usize) -> Option<&Measured> {
        let body = self.doc.node(self.copy_of(piece)?).ok()?.body;
        let measured = self.referring.as_ref()?.pieces[piece].measured.as_ref();
        measured.filter(|m| m.body == body)
    }

    /// The piece that a solid is like.
    pub fn piece_like(&self, id: NodeId) -> Option<usize> {
        let pieces = &self.referring.as_ref()?.pieces;
        pieces.iter().position(|p| p.copy == Some(id))
    }

    pub fn sees_piece(&self, piece: usize) -> bool {
        let Some(p) = self.referring.as_ref().and_then(|r| r.pieces.get(piece)) else {
            return false;
        };
        p.seen.unwrap_or_else(|| self.copy_of(piece).is_none())
    }

    pub fn chosen_piece(&self) -> Option<(usize, &Referred)> {
        let r = self.referring.as_ref()?;
        Some((r.chosen?, &r.pieces[r.chosen?]))
    }

    /// The solids of another document are like none of the pieces.
    pub(super) fn forget_copies(&mut self) {
        let Some(r) = &mut self.referring else {
            return;
        };
        r.work = None;
        r.waiting.clear();
        for p in &mut r.pieces {
            (p.copy, p.measured) = (None, None);
        }
    }

    /// Whether there was one.
    pub(super) fn put_down_piece(&mut self) -> bool {
        let r = self.referring.as_mut();
        r.is_some_and(|r| r.chosen.take().is_some())
    }

    pub(super) fn color_deviation(&mut self) -> Result<String, String> {
        let r = self.reference()?;
        r.colored = !r.colored;
        Ok(String::from(if r.colored {
            "coloured by how far off it is"
        } else {
            "in their own colours"
        }))
    }

    /// What is to be seen of it.
    pub(super) fn reference_bounds(&self) -> Aabb {
        let mut all = Aabb::EMPTY;
        let pieces = self.referring.iter().flat_map(|r| &r.pieces);
        for (_, p) in pieces.enumerate().filter(|(i, _)| self.sees_piece(*i)) {
            all = all.union(&p.piece.bounds());
        }
        all
    }

    pub(super) fn open_reference(&mut self, path: PathBuf) -> Result<String, String> {
        let bytes =
            std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let read = w3d_format::three_mf::read(&bytes)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let found = read.len();
        let read: Vec<Piece> = read
            .into_iter()
            .filter(|p| p.volume().abs() > SCRAP)
            .collect();
        if read.is_empty() {
            return Err(format!("there is nothing solid in {}", path.display()));
        }
        let scraps = found - read.len();
        // In the middle of the grid, and as high as it is: where it was to be on
        // the bed of a printer says nothing.
        let all = read.iter().fold(Aabb::EMPTY, |a, p| a.union(&p.bounds()));
        let middle = Vec3::new(all.center().x, all.center().y, all.min.z);
        let read: Vec<Piece> = read.into_iter().map(|p| p.shifted(middle * -1.0)).collect();
        let mut many: HashMap<String, usize> = HashMap::new();
        for p in &read {
            *many.entry(p.name.clone()).or_default() += 1;
        }
        let pieces: Vec<Referred> = read
            .into_iter()
            .enumerate()
            .map(|(i, piece)| Referred {
                name: match piece.name.as_str() {
                    "" => format!("Piece {}", i + 1),
                    name if many[name] > 1 => format!("{name} {}", i + 1),
                    name => name.to_owned(),
                },
                mesh: piece.shown(),
                piece: Arc::new(piece),
                seen: None,
                copy: None,
                measured: None,
                refused: None,
            })
            .collect();
        let name = path.file_stem().map_or_else(String::new, |s| {
            let s = s.to_string_lossy();
            s.into_owned()
        });
        let mut message = format!("{} pieces to work from in {name}", pieces.len());
        if scraps > 0 {
            message += &format!("; {scraps} with nothing in them left out");
        }
        let which = self.referring.as_ref().map_or(0, |r| r.which + 1);
        self.referring = Some(Referring {
            which,
            name,
            pieces,
            chosen: None,
            hovered: None,
            colored: false,
            waiting: VecDeque::new(),
            work: None,
        });
        // Coarser than what is made by hand, and finer than it can be printed: a
        // piece of a model has as many outlines as it needs.
        self.doc.set_quality(TO_COPY);
        let all = self.doc.visible_bounds().union(&self.reference_bounds());
        self.camera.fit(&all);
        Ok(message)
    }

    fn reference(&mut self) -> Result<&mut Referring, String> {
        let none = || String::from("no model is open to work from");
        self.referring.as_mut().ok_or_else(none)
    }

    pub(super) fn choose_piece(&mut self, piece: usize) -> Result<String, String> {
        let r = self.reference()?;
        let name = r.pieces.get(piece).map(|p| p.name.clone());
        r.chosen = name.is_some().then_some(piece);
        self.doc.clear_selection();
        self.selected_face = None;
        self.selected_edge = None;
        name.ok_or_else(|| String::from("there is no such piece"))
    }

    pub(super) fn see_piece(&mut self, piece: usize, seen: bool) -> Result<String, String> {
        if let Some(p) = self.reference()?.pieces.get_mut(piece) {
            p.seen = Some(seen);
        }
        Ok(String::from(if seen { "shown" } else { "hidden" }))
    }

    /// Whether any of it is seen, from what each piece says and not the copies.
    pub(super) fn see_pieces(&mut self, seen: bool) -> Result<String, String> {
        for p in &mut self.reference()?.pieces {
            p.seen = (!seen).then_some(false);
        }
        Ok(String::from(if seen {
            "what has no copy yet is shown"
        } else {
            "only the document is shown"
        }))
    }

    pub(super) fn copy_piece(&mut self) -> Result<String, String> {
        let chosen = self.reference()?.chosen;
        let piece = chosen.ok_or_else(|| String::from("choose a piece first"))?;
        self.copy_these([piece])
    }

    pub(super) fn copy_pieces(&mut self) -> Result<String, String> {
        let all = 0..self.reference()?.pieces.len();
        let mut left: Vec<usize> = all.filter(|i| self.copy_of(*i).is_none()).collect();
        // What takes long after what does not.
        let r = self.reference()?;
        left.sort_by_key(|i| r.pieces[*i].piece.triangles.len());
        self.copy_these(left)
    }

    fn copy_these(&mut self, these: impl IntoIterator<Item = usize>) -> Result<String, String> {
        if !self.supports(Capability::SteppedLoft) {
            return Err(String::from(Capability::SteppedLoft.absence()));
        }
        let r = self.reference()?;
        for i in these {
            if !r.waiting.contains(&i) {
                r.pieces[i].refused = None;
                r.waiting.push_back(i);
            }
        }
        match r.waiting.len() {
            0 => Err(String::from("every piece has its copy")),
            1 => Ok(String::from("copying a piece")),
            n => Ok(format!("copying {n} pieces")),
        }
    }

    pub(super) fn stop_copying(&mut self) -> Result<String, String> {
        let r = self.reference()?;
        r.waiting.clear();
        r.work = None;
        Ok(String::from("copying stopped"))
    }

    /// Measures the selected solid against the piece it is most in the place
    /// of, whoever made it and however.
    pub(super) fn measure_selected(&mut self) -> Result<String, String> {
        let [id] = self.selection()[..] else {
            return Err(String::from("select one solid to measure"));
        };
        let ours = self.doc.bounds(id).map_err(|e| e.to_string())?;
        let far = |p: &Referred| {
            let b = p.piece.bounds();
            (b.min - ours.min).length() + (b.max - ours.max).length()
        };
        let r = self.reference()?;
        let all = (0..r.pieces.len()).map(|i| (far(&r.pieces[i]), i));
        let (_, near) = all
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or_else(|| String::from("there is nothing to measure against"))?;
        for p in &mut r.pieces {
            p.copy = p.copy.filter(|c| *c != id);
        }
        r.pieces[near].copy = Some(id);
        Ok(format!("measuring against {}", r.pieces[near].name))
    }
}

impl<K: GeometryKernel + Default + 'static> Editor<K> {
    /// Takes what has been worked out since the last time, and starts what is
    /// next. Asked every frame; says whether anything is going on.
    pub fn attend(&mut self) -> bool {
        let Some(mut r) = self.referring.take() else {
            return false;
        };
        if let Some(work) = r.work.take() {
            self.go_on(&mut r, work);
        }
        if r.work.is_none() {
            self.begin(&mut r);
        }
        let busy = r.work.is_some();
        self.referring = Some(r);
        busy
    }

    fn begin(&mut self, r: &mut Referring) {
        let live = |p: &Referred| Some((p.copy?, self.doc.node(p.copy?).ok()?.body));
        // What is new or was changed since it was measured.
        let stale = r.pieces.iter().position(|p| {
            live(p).is_some_and(|(_, body)| p.measured.as_ref().is_none_or(|m| m.body != body))
        });
        let (news_out, news) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(i) = stale {
            let Some((id, body)) = live(&r.pieces[i]) else {
                return;
            };
            match self.doc.mesh(id) {
                Ok(mesh) => measure(r.pieces[i].piece.clone(), mesh.clone(), body, news_out),
                Err(e) => {
                    self.status = format!("could not measure it: {e}");
                    r.pieces[i].copy = None;
                    return;
                }
            }
            r.work = Some(Work {
                piece: i,
                doing: Doing::Measuring,
                news,
                stop,
            });
        } else if let Some(i) = r.waiting.pop_front() {
            let quality = self.doc.quality();
            let large = r.pieces[i].piece.triangles.len() > LARGE;
            let of = try_all::<K>(&r.pieces[i].piece, quality, &stop, &news_out);
            r.work = Some(Work {
                piece: i,
                doing: Doing::Copying {
                    best: None,
                    why: String::new(),
                    waiting: BTreeMap::new(),
                    next: 0,
                    look: if large { of / 4 } else { of / MEET.len() / 2 },
                },
                news,
                stop,
            });
        }
    }

    fn go_on(&mut self, r: &mut Referring, mut work: Work) {
        let name = r.pieces[work.piece].name.clone();
        let news = match work.news.try_recv() {
            Ok(news) => Some(news),
            Err(TryRecvError::Empty) => {
                r.work = Some(work);
                return;
            }
            Err(TryRecvError::Disconnected) => None,
        };
        let piece = &mut r.pieces[work.piece];
        match (news, &mut work.doing) {
            (Some(News::Measured(m)), _) => {
                self.status = format!(
                    "{name}: {:.3} mm off, 95 % of it within {:.3} and all within {:.2}",
                    m.mean(),
                    m.most(),
                    m.worst()
                );
                piece.measured = Some(*m);
            }
            (None, Doing::Measuring) => {
                self.status = format!("could not measure {name}");
                piece.copy = None;
            }
            (
                news,
                Doing::Copying {
                    best,
                    why,
                    waiting,
                    next,
                    look,
                },
            ) => {
                let over = news.is_none();
                if let Some(News::Tried(i, tried)) = news {
                    waiting.insert(i, tried);
                }
                // In their order, whichever was done first: the same piece has
                // the same copy every time.
                let mut enough = false;
                while let Some(tried) = waiting.remove(next).filter(|_| !enough) {
                    *next += 1;
                    match tried {
                        Ok(tried) => {
                            if best.as_ref().is_none_or(|b| tried.better(b)) {
                                *best = Some(tried);
                            }
                        }
                        // What the likeliest said is what is worth saying.
                        Err(e) if why.is_empty() => *why = e,
                        Err(_) => {}
                    }
                    enough = best
                        .as_ref()
                        .is_some_and(|b| b.closed && (b.worst < GOOD || *next >= *look));
                }
                if let Some(copy) = best.take_if(|_| over || enough) {
                    match self.doc.add_stack(name.clone(), &copy.runs) {
                        Ok(id) => {
                            piece.copy = Some(id);
                            let _ = self.doc.know_mesh(id, copy.mesh);
                            self.status = format!("copied {name}");
                        }
                        Err(e) => piece.refused = Some(e.to_string()),
                    }
                } else if over {
                    self.status = format!("could not copy {name}: {why}");
                    piece.refused = Some(why.clone());
                } else {
                    r.work = Some(work);
                }
            }
            (Some(News::Tried(..)), Doing::Measuring) => {}
        }
    }
}
