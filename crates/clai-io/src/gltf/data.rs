//! Reading the numbers behind an accessor. Files can contain anything, so every offset is
//! checked.

use crate::IoError;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use gltf::accessor::{DataType, Dimensions};
use gltf::buffer::{Source, View};
use gltf::{Accessor, Gltf};

/// Loads all buffers of a file.
pub fn buffers(
    file: &mut Gltf,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, IoError>,
) -> Result<Vec<Vec<u8>>, IoError> {
    let mut blob = file.blob.take();
    let buffers = file.document.buffers().map(|buffer| {
        let data = match buffer.source() {
            Source::Bin => blob
                .take()
                .ok_or_else(|| IoError::new("the binary part of the file is missing"))?,
            Source::Uri(uri) => match uri.strip_prefix("data:") {
                Some(rest) => {
                    let text = rest.split_once(";base64,").map(|(_, text)| text);
                    text.and_then(|text| {
                        let decoded = STANDARD.decode(text);
                        decoded.or_else(|_| STANDARD_NO_PAD.decode(text)).ok()
                    })
                    .ok_or_else(|| IoError::new("the embedded data is damaged"))?
                }
                None => read(&decode_uri(uri))?,
            },
        };
        if data.len() < buffer.length() {
            return Err(IoError(format!(
                "buffer {} has {} bytes instead of {}",
                buffer.index(),
                data.len(),
                buffer.length()
            )));
        }
        Ok(data)
    });
    buffers.collect()
}

fn decode_uri(uri: &str) -> String {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = tail.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match hex.map(|hex| u8::from_str_radix(hex, 16)) {
            Some(Ok(byte)) if *first == b'%' => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn component_size(kind: DataType) -> usize {
    match kind {
        DataType::I8 | DataType::U8 => 1,
        DataType::I16 | DataType::U16 => 2,
        DataType::U32 | DataType::F32 => 4,
    }
}

/// Reads one number. Normalized whole numbers become 0 to 1 or -1 to 1.
fn number(kind: DataType, normalized: bool, b: &[u8]) -> f64 {
    let (value, largest) = match kind {
        DataType::I8 => (f64::from(b[0] as i8), 127.0),
        DataType::U8 => (f64::from(b[0]), 255.0),
        DataType::I16 => (f64::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
        DataType::U16 => (f64::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
        DataType::U32 => {
            let value = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            (f64::from(value), f64::from(u32::MAX))
        }
        DataType::F32 => {
            return f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        }
    };
    if normalized {
        (value / largest).max(-1.0)
    } else {
        value
    }
}

/// Finds `count` entries of `size` bytes each. `None` if they exceed the data.
fn entries<'a>(
    view: &View,
    buffers: &'a [Vec<u8>],
    offset: usize,
    size: usize,
    count: usize,
) -> Option<impl Iterator<Item = &'a [u8]> + use<'a>> {
    let end = view.offset().checked_add(view.length())?;
    let data = buffers
        .get(view.buffer().index())?
        .get(view.offset()..end)?;
    let stride = view.stride().unwrap_or(size);
    if stride < size {
        return None;
    }
    if count > 0 {
        let last = offset.checked_add(stride.checked_mul(count - 1)?)?;
        data.get(last..last.checked_add(size)?)?;
    }
    Some((0..count).map(move |i| &data[offset + i * stride..][..size]))
}

/// Reads all entries of an accessor with `N` numbers each.
pub fn read<const N: usize>(
    accessor: &Accessor,
    buffers: &[Vec<u8>],
) -> Result<Vec<[f64; N]>, IoError> {
    let damaged = || IoError(format!("accessor {} is damaged", accessor.index()));
    let found = match accessor.dimensions() {
        Dimensions::Scalar => 1,
        Dimensions::Vec2 => 2,
        Dimensions::Vec3 => 3,
        Dimensions::Vec4 => 4,
        _ => 0,
    };
    if found != N {
        return Err(damaged());
    }
    let (kind, normalized) = (accessor.data_type(), accessor.normalized());
    let step = component_size(kind);
    let decode = |bytes: &[u8]| -> [f64; N] {
        std::array::from_fn(|i| number(kind, normalized, &bytes[i * step..]))
    };
    let count = accessor.count();
    let mut values = match accessor.view() {
        Some(view) => entries(&view, buffers, accessor.offset(), N * step, count)
            .ok_or_else(damaged)?
            .map(decode)
            .collect(),
        // Without data everything is zero. The sparse part below cannot be larger than the
        // file, so neither can a sensible count.
        None => {
            let size: usize = buffers.iter().map(Vec::len).sum();
            if accessor.sparse().is_none() || count > size.saturating_mul(1000) {
                return Err(damaged());
            }
            vec![[0.0; N]; count]
        }
    };
    if let Some(sparse) = accessor.sparse() {
        let indices = sparse.indices();
        let index_kind = match indices.index_type() {
            gltf::accessor::sparse::IndexType::U8 => DataType::U8,
            gltf::accessor::sparse::IndexType::U16 => DataType::U16,
            gltf::accessor::sparse::IndexType::U32 => DataType::U32,
        };
        let size = component_size(index_kind);
        let count = sparse.count();
        let positions = entries(&indices.view(), buffers, indices.offset(), size, count);
        let replacements = sparse.values();
        let (view, offset) = (replacements.view(), replacements.offset());
        let replacements = entries(&view, buffers, offset, N * step, count);
        let (positions, replacements) = positions.zip(replacements).ok_or_else(damaged)?;
        for (position, replacement) in positions.zip(replacements) {
            let index = number(index_kind, false, position) as usize;
            *values.get_mut(index).ok_or_else(damaged)? = decode(replacement);
        }
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_decoded() {
        assert_eq!(decode_uri("my%20model%C3%A4.bin"), "my modelä.bin");
        assert_eq!(decode_uri("100%.bin%2"), "100%.bin%2");
    }
}
