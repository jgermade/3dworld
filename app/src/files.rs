//! Where a document comes from and where it goes.
//!
//! On the desktop a file has a path, and a dialogue names one. A page in a
//! browser has neither: what is opened is handed over by the person, some time
//! after it was asked for, and what is saved is a download. So the editor reads
//! and writes by path through here, and in a browser the path is only a name and
//! what is behind it is [`shelf`], which the page empties and fills.

use std::path::{Path, PathBuf};

use w3d_core::kernel::GeometryKernel;

use crate::editor::{Command, Editor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Step,
    ThreeMf,
}

impl Kind {
    /// The first is what is written.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Document => &["w3d"],
            Self::Step => &["step", "stp"],
            Self::ThreeMf => &["3mf"],
        }
    }

    /// What is done with one of these, once there is one.
    pub fn opens(self, path: PathBuf) -> Command {
        match self {
            Self::Document => Command::OpenPath(path),
            Self::Step => Command::ImportStepPath(path),
            Self::ThreeMf => Command::OpenReferencePath(path),
        }
    }
}

/// Carries a command out, and asks for a file first if it needs one.
pub(crate) fn execute_command<K: GeometryKernel + Default>(
    editor: &mut Editor<K>,
    command: Command,
) {
    let named = |editor: &Editor<K>, kind| place(kind, editor.path());
    let command = match command {
        Command::Open => pick(Kind::Document),
        Command::ImportStep => pick(Kind::Step),
        Command::OpenReference => pick(Kind::ThreeMf),
        Command::SaveAs => rename(editor.path()).map(Command::SaveAsPath),
        Command::Save if editor.path().is_none() => rename(None).map(Command::SaveAsPath),
        Command::ExportStep => named(editor, Kind::Step).map(Command::ExportStepPath),
        Command::Export3mf { plate } => {
            named(editor, Kind::ThreeMf).map(|path| Command::Export3mfPath { plate, path })
        }
        command => Some(command),
    };
    if let Some(command) = command {
        editor.run(command);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod host {
    use super::{Kind, Path, PathBuf};

    fn dialogue(kind: Kind) -> rfd::FileDialog {
        let name = match kind {
            Kind::Document => "3D World Document (*.w3d)",
            Kind::Step => "STEP File (*.step, *.stp)",
            Kind::ThreeMf => "3MF File (*.3mf)",
        };
        rfd::FileDialog::new().add_filter(name, kind.endings())
    }

    pub fn pick(kind: Kind) -> Option<super::Command> {
        dialogue(kind).pick_file().map(|path| kind.opens(path))
    }

    pub fn place(kind: Kind, _of: Option<&Path>) -> Option<PathBuf> {
        dialogue(kind).save_file()
    }

    pub fn rename(_from: Option<&Path>) -> Option<PathBuf> {
        dialogue(Kind::Document).save_file()
    }

    pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    pub fn write(path: &Path, bytes: Vec<u8>) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }
}

#[cfg(target_arch = "wasm32")]
mod host {
    use super::{Kind, Path, PathBuf, shelf};

    /// Nothing yet: the page asks, and what is chosen comes back through
    /// [`shelf::put`] and [`Kind::opens`].
    pub fn pick(kind: Kind) -> Option<super::Command> {
        shelf::wish(shelf::Wish::Open(kind));
        None
    }

    pub use shelf::{place, read, write};

    pub fn rename(from: Option<&Path>) -> Option<PathBuf> {
        shelf::wish(shelf::Wish::Name(place(Kind::Document, from)?));
        None
    }
}

use host::{pick, place, rename};
pub(crate) use host::{read, write};

/// Files between the editor and a page.
#[cfg(any(target_arch = "wasm32", test))]
pub mod shelf {
    use super::{Kind, Path, PathBuf};
    use std::cell::RefCell;
    use std::io::{Error, ErrorKind, Result};

    /// What the page is to do.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Wish {
        /// Let a file be chosen, [`put`] it here and run [`Kind::opens`].
        Open(Kind),
        /// Ask what the document is to be called, and run `SaveAsPath`.
        Name(PathBuf),
        /// Give this to the person.
        Save(PathBuf, Vec<u8>),
    }

    thread_local! {
        static WISHES: RefCell<Vec<Wish>> = const { RefCell::new(Vec::new()) };
        static HANDED: RefCell<Option<(PathBuf, Vec<u8>)>> = const { RefCell::new(None) };
    }

    pub fn wish(wish: Wish) {
        WISHES.with_borrow_mut(|all| all.push(wish));
    }

    pub fn take() -> Vec<Wish> {
        WISHES.take()
    }

    /// A file that was chosen, until it is read.
    pub fn put(path: PathBuf, bytes: Vec<u8>) {
        HANDED.set(Some((path, bytes)));
    }

    pub fn read(path: &Path) -> Result<Vec<u8>> {
        match HANDED.take() {
            Some((name, bytes)) if name == path => Ok(bytes),
            _ => Err(Error::from(ErrorKind::NotFound)),
        }
    }

    /// Nothing says whether it arrived.
    #[allow(clippy::unnecessary_wraps)]
    pub fn write(path: &Path, bytes: Vec<u8>) -> Result<()> {
        wish(Wish::Save(path.to_owned(), bytes));
        Ok(())
    }

    /// What a download is called, which nobody is asked: beside the document.
    #[allow(clippy::unnecessary_wraps)]
    pub fn place(kind: Kind, of: Option<&Path>) -> Option<PathBuf> {
        let of = of.unwrap_or(Path::new("untitled"));
        Some(of.with_extension(kind.endings()[0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_handed_over_once_and_by_its_name() {
        let a = Path::new("a.w3d");
        shelf::put(a.to_owned(), vec![1]);
        assert!(shelf::read(Path::new("b.w3d")).is_err());
        shelf::put(a.to_owned(), vec![2]);
        assert_eq!(shelf::read(a).unwrap(), [2]);
        assert!(shelf::read(a).is_err());
    }

    #[test]
    fn what_is_written_is_a_wish_and_is_called_as_the_document_is() {
        let name = shelf::place(Kind::ThreeMf, Some(Path::new("hand.w3d"))).unwrap();
        shelf::write(&name, vec![7]).unwrap();
        let saved = shelf::Wish::Save(PathBuf::from("hand.3mf"), vec![7]);
        assert_eq!(shelf::take(), [saved]);
        assert!(shelf::take().is_empty());
        let name = shelf::place(Kind::Document, None);
        assert_eq!(name, Some(PathBuf::from("untitled.w3d")));
    }
}
