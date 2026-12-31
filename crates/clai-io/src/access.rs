//! Limits file access to some directories.

use std::io;
use std::path::{Component, Path, PathBuf};

/// The directories scripts may read and write.
#[derive(Clone, Debug)]
pub struct FileAccess {
    /// Relative paths start here.
    base: PathBuf,
    roots: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    #[error("'{0}' is outside the allowed directories, start clai with --allow to add one")]
    Outside(String),
    #[error("there is no file '{0}'")]
    NotFound(String),
    #[error("'{0}' is not a valid file name")]
    InvalidName(String),
    #[error("cannot open '{0}': {1}")]
    Io(String, io::Error),
}

impl FileAccess {
    /// Allows a directory, to which paths are relative, and others.
    pub fn new(base: &Path, others: &[PathBuf]) -> io::Result<Self> {
        let base = base.canonicalize()?;
        let mut roots = vec![base.clone()];
        for other in others {
            roots.push(base.join(other).canonicalize()?);
        }
        Ok(Self { base, roots })
    }

    /// The working directory in the usual notation.
    pub fn base(&self) -> String {
        let shown = self.base.display().to_string();
        // Windows puts this before real paths
        shown.strip_prefix(r"\\?\").unwrap_or(&shown).to_owned()
    }

    fn check(&self, real: PathBuf, shown: &str) -> Result<PathBuf, AccessError> {
        if self.roots.iter().any(|root| real.starts_with(root)) {
            Ok(real)
        } else {
            Err(AccessError::Outside(shown.to_owned()))
        }
    }

    /// The real path of an existing file. Links are followed before the check.
    pub fn existing(&self, path: &str) -> Result<PathBuf, AccessError> {
        match self.base.join(path).canonicalize() {
            Ok(real) => self.check(real, path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(AccessError::NotFound(path.to_owned()))
            }
            Err(error) => Err(AccessError::Io(path.to_owned(), error)),
        }
    }

    /// The real path of a file that may not exist yet, in a directory that may not exist
    /// yet either.
    pub fn new_file(&self, path: &str) -> Result<PathBuf, AccessError> {
        let invalid = || AccessError::InvalidName(path.to_owned());
        let full = self.base.join(path);
        // From the file upwards to the first directory that exists
        let mut missing = Vec::new();
        let mut existing = full.as_path();
        let real = loop {
            // Also finds links whose target is missing, which must not be written through
            if existing.symlink_metadata().is_ok() {
                break existing
                    .canonicalize()
                    .map_err(|error| AccessError::Io(path.to_owned(), error))?;
            }
            match existing.components().next_back() {
                Some(Component::Normal(name)) => missing.push(name),
                _ => return Err(invalid()),
            }
            existing = existing.parent().ok_or_else(invalid)?;
        };
        if missing.is_empty() && !real.is_file() || !missing.is_empty() && !real.is_dir() {
            return Err(invalid());
        }
        for name in &missing {
            let name = name.to_string_lossy();
            if name.contains(|c: char| c.is_control() || r#"<>:"|?*\"#.contains(c)) {
                return Err(invalid());
            }
        }
        let real = self.check(real, path)?;
        Ok(missing
            .iter()
            .rev()
            .fold(real, |path, name| path.join(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_allowed_directories_are_reachable() {
        let temp = std::env::temp_dir().join(format!("clai-access-{}", std::process::id()));
        for dir in ["work/models", "extra", "secret"] {
            fs::create_dir_all(temp.join(dir)).unwrap();
        }
        for file in ["work/models/a.obj", "extra/b.obj", "secret/c.obj"] {
            fs::write(temp.join(file), "").unwrap();
        }
        let access = FileAccess::new(&temp.join("work"), &[PathBuf::from("../extra")]).unwrap();
        let real = temp.canonicalize().unwrap();

        let a = access.existing("models/a.obj").unwrap();
        assert_eq!(a, real.join("work").join("models").join("a.obj"));
        assert!(access.existing("../extra/b.obj").is_ok());
        let absolute = temp.join("extra/b.obj");
        assert!(access.existing(absolute.to_str().unwrap()).is_ok());
        let new = access.new_file("new/deep/d.glb").unwrap();
        assert_eq!(
            new,
            real.join("work").join("new").join("deep").join("d.glb")
        );
        assert_eq!(access.new_file("models/a.obj").unwrap(), a);

        let outside = |result| matches!(result, Err(AccessError::Outside(_)));
        assert!(outside(access.existing("../secret/c.obj")));
        assert!(outside(access.new_file("../secret/c.obj")));
        assert!(outside(access.new_file("../secret/d.obj")));
        assert!(outside(access.new_file("models/../../secret/d.obj")));
        let absolute = temp.join("secret/d.obj");
        assert!(outside(access.new_file(absolute.to_str().unwrap())));

        let invalid = |result| matches!(result, Err(AccessError::InvalidName(_)));
        assert!(invalid(access.new_file("models")));
        // Windows resolves the dots itself and reports the directory as outside
        assert!(access.new_file("missing/../../../x.obj").is_err());
        assert!(invalid(access.new_file("models/a.obj/b.obj")));
        assert!(invalid(access.new_file("models/a:b.obj")));
        assert!(matches!(
            access.existing("models/x.obj"),
            Err(AccessError::NotFound(_))
        ));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(temp.join("secret"), temp.join("work/link")).unwrap();
            assert!(outside(access.existing("link/c.obj")));
            assert!(outside(access.new_file("link/d.obj")));
            std::os::unix::fs::symlink(temp.join("secret/e"), temp.join("work/e.obj")).unwrap();
            assert!(access.new_file("e.obj").is_err());
        }
        fs::remove_dir_all(&temp).unwrap();
    }
}
