//! The files that a USD file consists of. They are only read through the function that checks
//! access, never directly.

use crate::IoError;
use openusd::ar::{Asset, AssetBuffer, ResolvedPath, Resolver, split_package_relative_path_outer};
use openusd::usdz::{package_contains, package_entry};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::io::{self, Cursor};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

/// Files can refer to others that refer to others.
const MAX_FILES: usize = 1000;
const EXTENSIONS: [&str; 4] = [".usd", ".usda", ".usdc", ".usdz"];

/// Files by their path relative to the first one. Clones share their content.
#[derive(Clone, Default)]
pub struct Files(Rc<RefCell<Content>>);

#[derive(Default)]
struct Content {
    /// `None` for files that could not be read.
    known: HashMap<String, Option<Arc<[u8]>>>,
    /// What was asked for, but is not known yet.
    wanted: BTreeSet<String>,
}

impl Files {
    pub fn add(&self, path: &str, bytes: &[u8]) {
        let bytes = Some(Arc::from(bytes));
        self.0.borrow_mut().known.insert(path.to_owned(), bytes);
    }

    /// Loads what was asked for. Returns whether there is something new.
    pub fn load(
        &self,
        read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
        warnings: &mut Vec<String>,
    ) -> Result<bool, IoError> {
        let content = &mut *self.0.borrow_mut();
        let mut has_new = false;
        for path in std::mem::take(&mut content.wanted) {
            if content.known.len() >= MAX_FILES {
                let message = format!("the file refers to more than {MAX_FILES} others");
                return Err(IoError(message));
            }
            let bytes = match read(&path) {
                Ok(bytes) => Some(Arc::from(bytes)),
                Err(IoError(message)) => {
                    warnings.push(message);
                    None
                }
            };
            has_new |= bytes.is_some();
            content.known.insert(path, bytes);
        }
        Ok(has_new)
    }
}

/// A path relative to the directory of another file, without detours.
fn join(path: &str, anchor: Option<&ResolvedPath>) -> String {
    let anchor = anchor.map(|anchor| anchor.to_string().replace('\\', "/"));
    let directory = anchor.as_deref().and_then(|anchor| anchor.rsplit_once('/'));
    let path = path.replace('\\', "/");
    let is_absolute = path.starts_with('/') || path.contains(':');
    let whole = match directory {
        Some((directory, _)) if !is_absolute => format!("{directory}/{path}"),
        _ => path,
    };
    let mut parts: Vec<&str> = Vec::new();
    for (i, part) in whole.split('/').enumerate() {
        match part {
            "" if i > 0 => {}
            "." => {}
            ".." if parts.last().is_some_and(|last| !matches!(*last, ".." | "")) => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

impl Resolver for Files {
    fn create_identifier(&self, path: &str, anchor: Option<&ResolvedPath>) -> String {
        join(path, anchor)
    }

    fn resolve(&self, path: &str) -> Option<ResolvedPath> {
        if let Some((archive, inner)) = split_package_relative_path_outer(path) {
            let archive = self.resolve(&archive)?.to_string();
            let is_there = package_contains(self, &archive, &inner);
            return is_there.then(|| ResolvedPath::new(path));
        }
        let path = join(path, None);
        let content = &mut *self.0.borrow_mut();
        match content.known.get(&path) {
            Some(Some(_)) => Some(ResolvedPath::new(path)),
            Some(None) => None,
            None => {
                let lower = path.to_lowercase();
                // Images are of no use yet
                if EXTENSIONS
                    .iter()
                    .any(|extension| lower.ends_with(extension))
                {
                    content.wanted.insert(path);
                }
                None
            }
        }
    }

    fn resolve_for_new_asset(&self, _path: &str) -> Option<ResolvedPath> {
        None
    }

    fn open_asset(&self, path: &ResolvedPath) -> io::Result<Box<dyn Asset>> {
        let path = path.to_string();
        if let Some((archive, inner)) = split_package_relative_path_outer(&path) {
            let bytes = package_entry(self, &archive, &inner).map_err(io::Error::other)?;
            return Ok(Box::new(Cursor::new(bytes)));
        }
        let path = join(&path, None);
        let bytes = self.0.borrow().known.get(&path).cloned().flatten();
        let bytes = bytes.ok_or(io::ErrorKind::NotFound)?;
        Ok(Box::new(Cursor::new(AssetBuffer::from(bytes))))
    }

    fn modification_timestamp(&self, _path: &str, _resolved: &ResolvedPath) -> Option<SystemTime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_relative_to_the_first_file() {
        let anchor = ResolvedPath::new("parts/wheel.usda");
        for (path, expected) in [
            ("./tyre.usda", "parts/tyre.usda"),
            ("tyre.usda", "parts/tyre.usda"),
            ("../body.usda", "body.usda"),
            ("../../secret.usda", "../secret.usda"),
            ("/secret.usda", "/secret.usda"),
            ("C:\\secret.usda", "C:/secret.usda"),
        ] {
            assert_eq!(join(path, Some(&anchor)), expected);
        }
        assert_eq!(
            join("./a.usda", Some(&ResolvedPath::new("b.usda"))),
            "a.usda"
        );
    }
}
