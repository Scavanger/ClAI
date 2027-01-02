//! Reading ZIP archives that come from elsewhere.

use crate::IoError;
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// Limits the damage a manipulated file can do.
pub const MAX_FILE_SIZE: u64 = 4 << 30;

/// Reads one file of the archive, which must not be larger than announced. `None` if it does
/// not exist.
pub fn read(archive: &mut Archive, name: &str, limit: u64) -> Result<Option<Vec<u8>>, IoError> {
    let Ok(file) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut content = Vec::new();
    let damaged = |problem: &dyn std::fmt::Display| {
        IoError(format!("the file is damaged: {name}: {problem}"))
    };
    file.take(limit + 1)
        .read_to_end(&mut content)
        .map_err(|error| damaged(&error))?;
    if content.len() as u64 > limit {
        return Err(damaged(&"too large"));
    }
    Ok(Some(content))
}
