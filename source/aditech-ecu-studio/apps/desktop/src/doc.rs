//! A file open in the studio, with undo/redo.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use ecu_core::Image;
use ecu_library::{Library, Match};
use ecu_maps::map::Edit;
use ecu_maps::tune::{self, Group, Ini, Tune};
use ecu_maps::MapDef;

/// A new number for every state of every document.
fn next_rev() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A tune file (`.msq`) as the map editor sees it.
pub struct TuneDoc {
    pub tune: Tune,
    pub ini: Option<Ini>,
    pub groups: Vec<Group>,
    pub defs: Vec<MapDef>,
    /// the numbers of the tune, with their own undo
    pub doc: Doc,
    /// a new number whenever `defs` change
    pub id: u64,
}

impl TuneDoc {
    fn new(name: &str, tune: Tune) -> TuneDoc {
        let doc = Doc::plain(name, tune.image());
        let mut t = TuneDoc { tune, ini: None, groups: vec![], defs: vec![], doc, id: 0 };
        t.define(None);
        t
    }

    /// Names the tables by a firmware definition, or by the names the program knows.
    pub fn define(&mut self, ini: Option<Ini>) {
        (self.groups, self.defs) = self.tune.maps(ini.as_ref()).into_iter().unzip();
        self.ini = ini;
        self.id = next_rev();
    }

    /// How many values differ from the opened file.
    pub fn changed(&self) -> usize {
        self.doc.image.data.chunks(4).zip(self.doc.original.chunks(4)).filter(|(a, b)| a != b).count()
    }
}

pub struct Doc {
    pub path: PathBuf,
    pub name: String,
    pub image: Image,
    /// raw file hashes (of the file as it is on disk)
    pub file_hashes: ecu_core::hash::Hashes,
    /// hashes of the memory contents when opened
    pub data_hashes: ecu_core::hash::Hashes,
    /// memory contents when opened (to show what changed)
    pub original: Vec<u8>,
    pub undo: Vec<Edit>,
    pub redo: Vec<Edit>,
    /// number of changes from the opened state (0 = unchanged)
    changes: i64,
    /// differs whenever the contents (or the open file) changed
    pub rev: u64,
    pub lib_match: Option<Match>,
    pub backup_id: Option<i64>,
    pub ids: Vec<ecu_core::strings::Found>,
    /// set when the file is a tune: its maps are edited there, not in `image`
    pub tune: Option<Box<TuneDoc>>,
    /// why a file that looks like a tune could not be read
    pub tune_error: Option<String>,
}

impl Doc {
    pub fn open(path: &Path) -> Result<Doc, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let image = Image::parse(&bytes).map_err(|e| e.to_string())?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        Ok(Doc { path: path.to_path_buf(), file_hashes: ecu_core::hash::all(&bytes), ..Doc::from_image(&name, image) })
    }

    /// A document made from bytes already in memory (library copies, demo files).
    pub fn from_image(name: &str, image: Image) -> Doc {
        let mut d = Doc::plain(name, image);
        if tune::is_tune(&d.image.data) {
            match Tune::parse(&d.image.data) {
                Ok(t) => {
                    d.ids.clear();
                    d.tune = Some(Box::new(TuneDoc::new(name, t)));
                }
                Err(e) => d.tune_error = Some(e.to_string()),
            }
        }
        d
    }

    fn plain(name: &str, image: Image) -> Doc {
        let ids = ecu_core::strings::identifiers(&image.data, 40);
        let h = ecu_core::hash::all(&image.data);
        Doc { path: PathBuf::from(name), name: name.to_string(), file_hashes: h.clone(), data_hashes: h, original: image.data.clone(), image, undo: vec![], redo: vec![], changes: 0, rev: next_rev(), lib_match: None, backup_id: None, ids, tune: None, tune_error: None }
    }

    pub fn identify(&mut self, lib: &Library) {
        self.lib_match = lib.identify(&self.image).ok();
    }

    pub fn lib_match_is_unknown(&self) -> bool {
        matches!(self.lib_match, Some(Match::Unknown) | None)
    }

    pub fn modified(&self) -> bool {
        self.changes != 0 || self.tune.as_ref().is_some_and(|t| t.doc.modified())
    }

    /// The document the map editor works on.
    pub fn for_maps(&self) -> &Doc {
        self.tune.as_ref().map_or(self, |t| &t.doc)
    }

    pub fn for_maps_mut(&mut self) -> &mut Doc {
        if self.tune.is_none() {
            return self;
        }
        &mut self.tune.as_mut().expect("checked above").doc
    }

    /// The contents as they would be saved.
    pub fn contents(&self) -> Cow<'_, Image> {
        match &self.tune {
            Some(t) if t.changed() > 0 => Cow::Owned(Image::from_bin(t.tune.render(&self.image.data, &t.doc.image, &t.defs))),
            _ => Cow::Borrowed(&self.image),
        }
    }

    pub fn push(&mut self, e: Edit) {
        self.undo.push(e);
        self.redo.clear();
        self.changes += 1;
        self.rev = next_rev();
    }

    /// Writes bytes at a data offset as one undoable step.
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> bool {
        let Some(dst) = self.image.data.get_mut(offset..offset + bytes.len()) else { return false };
        if dst == bytes {
            return false;
        }
        let old = dst.to_vec();
        dst.copy_from_slice(bytes);
        self.push(Edit { offset, old, new: bytes.to_vec() });
        true
    }

    pub fn do_undo(&mut self) -> bool {
        let Some(e) = self.undo.pop() else { return false };
        ecu_maps::map::apply(&mut self.image, &e, false);
        self.redo.push(e);
        self.changes -= 1;
        self.rev = next_rev();
        true
    }

    pub fn do_redo(&mut self) -> bool {
        let Some(e) = self.redo.pop() else { return false };
        ecu_maps::map::apply(&mut self.image, &e, true);
        self.undo.push(e);
        self.changes += 1;
        self.rev = next_rev();
        true
    }

    /// Marks the current contents as saved.
    pub fn saved(&mut self) {
        self.changes = 0;
        if let Some(t) = &mut self.tune {
            t.doc.changes = 0;
        }
    }

    /// How much was changed, in words.
    pub fn changed_text(&self) -> String {
        match &self.tune {
            Some(t) => crate::i18n::tf("{0} ค่า", &[t.changed().to_string()]),
            None => crate::i18n::tf("{0} ไบต์", &[self.changed_bytes().to_string()]),
        }
    }

    pub fn has_changes(&self) -> bool {
        self.tune.as_ref().map_or(self.changed_bytes(), |t| t.changed()) > 0
    }

    /// Bytes that differ from the opened file.
    pub fn changed_bytes(&self) -> usize {
        self.image.data.iter().zip(&self.original).filter(|(a, b)| a != b).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tune_is_edited_as_maps_and_saved_as_text() {
        let msq = "<?xml version=\"1.0\"?><msq><versionInfo signature=\"speeduino 202501\"/><page><constant cols=\"2\" digits=\"0\" name=\"veTable\" rows=\"2\" units=\"%\">10.0 20.0 30.0 40.0</constant></page></msq>";
        let mut d = Doc::from_image("a.msq", Image::from_bin(msq.into()));
        assert!(!d.modified() && !d.has_changes());
        assert_eq!(d.contents().data, msq.as_bytes());
        let def = d.tune.as_ref().unwrap().defs[0].clone();
        let m = d.for_maps_mut();
        let off = def.cell_offset(&m.image, 1, 0).unwrap();
        assert!(m.write(off, &35f32.to_be_bytes()));
        assert!(d.modified() && d.has_changes());
        // the file as opened stays; the saved one has the new value
        assert_eq!(d.image.data, msq.as_bytes());
        assert_eq!(String::from_utf8(d.contents().data.clone()).unwrap(), msq.replace("30.0", "35.0"));
        assert!(d.for_maps_mut().do_undo());
        assert!(!d.modified());
        d.for_maps_mut().do_redo();
        d.saved();
        assert!(!d.modified());
        let bad = Doc::from_image("b.msq", Image::from_bin(b"<msq><page></page></msq>".to_vec()));
        assert!(bad.tune.is_none() && bad.tune_error.is_some());
    }
}
