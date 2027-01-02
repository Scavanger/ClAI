//! Named data layers on vertices, corners, edges and faces.

use glam::{DVec2, DVec3, DVec4};
use std::fmt::Debug;

/// Corner layer with the first texture coordinates.
pub const UV0: &str = "uv0";
/// Corner layer with normals that replace the calculated ones.
pub const NORMAL: &str = "normal";
/// Corner layer with linear RGBA colours.
pub const COLOR: &str = "color";

/// Face layer with the largest angle at which edges look smooth, in degrees. Zero stands for the
/// usual angle, and a negative value for a flat look.
pub const SMOOTH: &str = "smooth";
/// Edge layer with a fixed look: 1 for hard, -1 for smooth and 0 if it depends on the angle.
pub const LOOK: &str = "look";
/// Edge layer with the resistance against a subdivision, from 0 for smooth to 1 for sharp.
pub const CREASE: &str = "crease";
/// Edge layer that says where a texture may be cut: 1 for a seam, -1 for an edge that stays whole
/// and 0 if the unwrapping decides.
pub const SEAM: &str = "seam";

/// The elements a layer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Vert,
    /// Indexed by half-edge. Entries of half-edges without a face are unused.
    Corner,
    Edge,
    Face,
}

mod sealed {
    pub trait Sealed {}
}

/// A type that can be stored in a layer.
pub trait AttrType: sealed::Sealed + Copy + Default + PartialEq + Debug {
    const NAME: &'static str;
    #[doc(hidden)]
    fn wrap(values: Vec<Self>) -> Values;
    #[doc(hidden)]
    fn slice(values: &Values) -> Option<&[Self]>;
    #[doc(hidden)]
    fn slice_mut(values: &mut Values) -> Option<&mut [Self]>;
    /// The value at `t` between two others, for `t` from 0 to 1.
    #[doc(hidden)]
    fn mix(a: Self, b: Self, t: f64) -> Self;
}

/// Values without anything in between.
fn nearest<T>(a: T, b: T, t: f64) -> T {
    if t < 0.5 { a } else { b }
}

fn blend<T>(a: T, b: T, t: f64) -> T
where
    T: std::ops::Mul<f64, Output = T> + std::ops::Add<Output = T>,
{
    a * (1.0 - t) + b * t
}

macro_rules! attr_types {
    ($($variant:ident($ty:ty) $name:literal $mix:ident),* $(,)?) => {
        /// The values of one layer.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Values {
            $($variant(Vec<$ty>)),*
        }

        impl Values {
            pub fn type_name(&self) -> &'static str {
                match self {
                    $(Values::$variant(_) => $name),*
                }
            }

            /// Number of entries.
            pub fn len(&self) -> usize {
                match self {
                    $(Values::$variant(v) => v.len()),*
                }
            }

            fn resize(&mut self, len: usize) {
                match self {
                    $(Values::$variant(v) => v.resize(len, Default::default())),*
                }
            }

            pub fn is_empty(&self) -> bool {
                self.len() == 0
            }

            /// Entry `i` of the result is the entry `sources[i]`.
            pub(crate) fn gathered(&self, sources: &[u32]) -> Self {
                match self {
                    $(Values::$variant(v) => {
                        Values::$variant(sources.iter().map(|&s| v[s as usize]).collect())
                    }),*
                }
            }

            /// Entry `targets[i]` of the result is the entry `i`, others are default values.
            pub(crate) fn scattered(&self, targets: &[u32], len: usize) -> Self {
                match self {
                    $(Values::$variant(v) => {
                        let mut result = vec![Default::default(); len];
                        for (&target, &value) in targets.iter().zip(v) {
                            result[target as usize] = value;
                        }
                        Values::$variant(result)
                    }),*
                }
            }

            /// Sets the entry `to` to the entry `from` of another list of the same type.
            fn copy_from(&mut self, source: &Self, from: usize, to: usize) {
                match (self, source) {
                    $((Values::$variant(a), Values::$variant(b)) => a[to] = b[from],)*
                    _ => {}
                }
            }

            fn copy(&mut self, from: usize, to: usize) {
                match self {
                    $(Values::$variant(v) => v[to] = v[from]),*
                }
            }

            fn is_same(&self, a: usize, b: usize) -> bool {
                match self {
                    $(Values::$variant(v) => v[a] == v[b]),*
                }
            }

            fn mix(&mut self, [a, b]: [usize; 2], t: f64, to: usize) {
                match self {
                    $(Values::$variant(v) => v[to] = AttrType::mix(v[a], v[b], t)),*
                }
            }

            /// Sets the entry `to` to a mixture of three entries of another list of the
            /// same type.
            fn blend_from(&mut self, source: &Self, from: [usize; 3], parts: [f64; 3], to: usize) {
                let [a, b, c] = from;
                let first = parts[0] + parts[1];
                let t = if first > 0.0 { parts[1] / first } else { 0.0 };
                match (self, source) {
                    $((Values::$variant(v), Values::$variant(s)) => {
                        v[to] = AttrType::mix(AttrType::mix(s[a], s[b], t), s[c], parts[2]);
                    })*
                    _ => {}
                }
            }

            /// Adds the entries of another list. Returns whether it has the same type.
            fn append(&mut self, other: &Self) -> bool {
                match (self, other) {
                    $((Values::$variant(a), Values::$variant(b)) => a.extend_from_slice(b),)*
                    _ => return false,
                }
                true
            }

            /// As many default values of the same type.
            fn blank(&self, len: usize) -> Self {
                match self {
                    $(Values::$variant(_) => Values::$variant(vec![Default::default(); len])),*
                }
            }

            /// Used memory in bytes.
            fn byte_size(&self) -> usize {
                match self {
                    $(Values::$variant(v) => std::mem::size_of_val(&v[..])),*
                }
            }
        }

        $(
            impl sealed::Sealed for $ty {}
            impl AttrType for $ty {
                const NAME: &'static str = $name;
                fn wrap(values: Vec<Self>) -> Values {
                    Values::$variant(values)
                }
                fn slice(values: &Values) -> Option<&[Self]> {
                    match values {
                        Values::$variant(v) => Some(v),
                        _ => None,
                    }
                }
                fn slice_mut(values: &mut Values) -> Option<&mut [Self]> {
                    match values {
                        Values::$variant(v) => Some(v),
                        _ => None,
                    }
                }
                fn mix(a: Self, b: Self, t: f64) -> Self {
                    $mix(a, b, t)
                }
            }
        )*
    };
}

attr_types! {
    Bool(bool) "bool" nearest,
    Int(i32) "int" nearest,
    Int4([i32; 4]) "int4" nearest,
    Float(f64) "float" blend,
    Vec2(DVec2) "vec2" blend,
    Vec3(DVec3) "vec3" blend,
    Vec4(DVec4) "vec4" blend,
}

/// The layer exists with another type.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("layer '{layer}' holds {found} values, not {wanted}")]
pub struct TypeMismatch {
    pub layer: String,
    pub found: &'static str,
    pub wanted: &'static str,
}

/// All layers of one domain. Each has one entry per element slot.
#[derive(Clone, Debug, Default)]
pub struct Layers {
    len: usize,
    layers: Vec<(String, Values)>,
}

impl Layers {
    /// Number of entries in every layer.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn has_no_layers(&self) -> bool {
        self.layers.is_empty()
    }

    /// Names and values in the order in which the layers were added.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Values)> {
        self.layers.iter().map(|(name, v)| (name.as_str(), v))
    }

    /// The layer `name` if it exists with this type.
    pub fn get<T: AttrType>(&self, name: &str) -> Option<&[T]> {
        let (_, values) = self.layers.iter().find(|(n, _)| n == name)?;
        T::slice(values)
    }

    /// The names of all layers with texture coordinates.
    pub(crate) fn uv_names(&self) -> Vec<String> {
        let layers = self.layers.iter();
        let layers = layers.filter(|(name, v)| name.starts_with("uv") && DVec2::slice(v).is_some());
        layers.map(|(name, _)| name.clone()).collect()
    }

    /// Like [`Layers::get`], for changing the values.
    pub fn get_mut<T: AttrType>(&mut self, name: &str) -> Option<&mut [T]> {
        let (_, values) = self.layers.iter_mut().find(|(n, _)| n == name)?;
        T::slice_mut(values)
    }

    /// The layer `name`, added with default values if it does not exist.
    pub fn ensure<T: AttrType>(&mut self, name: &str) -> Result<&mut [T], TypeMismatch> {
        let index = match self.layers.iter().position(|(n, _)| n == name) {
            Some(index) => index,
            None => {
                let values = T::wrap(vec![T::default(); self.len]);
                self.layers.push((name.to_owned(), values));
                self.layers.len() - 1
            }
        };
        let values = &mut self.layers[index].1;
        let found = values.type_name();
        T::slice_mut(values).ok_or_else(|| TypeMismatch {
            layer: name.to_owned(),
            found,
            wanted: T::NAME,
        })
    }

    /// Returns whether the layer existed.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.layers.len();
        self.layers.retain(|(n, _)| n != name);
        self.layers.len() != before
    }

    pub(crate) fn resize(&mut self, len: usize) {
        self.len = len;
        for (_, values) in &mut self.layers {
            values.resize(len);
        }
    }

    /// Sets every layer's entry `to` to its entry `from`.
    pub(crate) fn copy(&mut self, from: usize, to: usize) {
        for (_, values) in &mut self.layers {
            values.copy(from, to);
        }
    }

    /// Whether two entries are equal in all layers except for one.
    pub(crate) fn is_same(&self, a: usize, b: usize, except: &str) -> bool {
        let mut layers = self.layers.iter().filter(|(name, _)| name != except);
        layers.all(|(_, values)| values.is_same(a, b))
    }

    /// Sets every layer's entry `to` to the value at `t` between two other entries.
    pub(crate) fn mix(&mut self, between: [usize; 2], t: f64, to: usize) {
        for (_, values) in &mut self.layers {
            values.mix(between, t, to);
        }
    }

    /// Like [`Layers::copy`], but reads from an earlier state of the same layers.
    pub(crate) fn copy_from(&mut self, source: &Self, from: usize, to: usize) {
        for ((_, values), (_, source)) in self.layers.iter_mut().zip(&source.layers) {
            values.copy_from(source, from, to);
        }
    }

    /// Sets every layer's entry `to` to a mixture of three entries of an earlier state of the
    /// same layers. The parts add up to one.
    pub(crate) fn blend_from(
        &mut self,
        source: &Self,
        from: [usize; 3],
        parts: [f64; 3],
        to: usize,
    ) {
        for ((_, values), (_, source)) in self.layers.iter_mut().zip(&source.layers) {
            values.blend_from(source, from, parts, to);
        }
    }

    /// Adds the entries of other layers. Where a layer is missing on one side or has another
    /// type there, its entries are default values.
    pub(crate) fn append(&mut self, other: &Self) {
        for (name, values) in &other.layers {
            self.insert(name, |len| values.blank(len));
        }
        self.len += other.len;
        for (name, values) in &mut self.layers {
            let added = other.layers.iter().find(|(n, _)| n == name);
            if !added.is_some_and(|(_, added)| values.append(added)) {
                values.resize(self.len);
            }
        }
    }

    pub(crate) fn gather(&mut self, sources: &[u32]) {
        self.len = sources.len();
        for (_, values) in &mut self.layers {
            *values = values.gathered(sources);
        }
    }

    /// Adds a layer whose values depend on the number of entries. Returns whether the name
    /// was still free.
    pub(crate) fn insert(&mut self, name: &str, values: impl FnOnce(usize) -> Values) -> bool {
        let is_free = self.layers.iter().all(|(n, _)| n != name);
        if is_free {
            self.layers.push((name.to_owned(), values(self.len)));
        }
        is_free
    }

    pub(crate) fn byte_size(&self) -> usize {
        self.layers.iter().map(|(_, v)| v.byte_size()).sum()
    }

    pub(crate) fn is_consistent(&self, len: usize) -> bool {
        self.len == len && self.layers.iter().all(|(_, v)| v.len() == len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_keep_their_type_and_length() {
        let mut layers = Layers::default();
        layers.resize(2);
        layers.ensure::<f64>("crease").unwrap()[1] = 0.5;
        layers.resize(3);
        assert_eq!(layers.get::<f64>("crease"), Some(&[0.0, 0.5, 0.0][..]));
        assert_eq!(layers.get::<bool>("crease"), None);
        let error = layers.ensure::<bool>("crease").unwrap_err();
        assert_eq!(
            error.to_string(),
            "layer 'crease' holds float values, not bool"
        );

        let mut other = Layers::default();
        other.resize(1);
        other.ensure::<f64>("crease").unwrap()[0] = 2.0;
        other.ensure::<bool>("pin").unwrap()[0] = true;
        let mut both = layers.clone();
        both.append(&other);
        assert!(both.is_consistent(4));
        assert_eq!(both.get("crease"), Some(&[0.0, 0.5, 0.0, 2.0][..]));
        assert_eq!(both.get("pin"), Some(&[false, false, false, true][..]));
        let old = both.clone();
        both.blend_from(&old, [3, 1, 0], [0.25, 0.25, 0.5], 2);
        assert_eq!(both.get::<f64>("crease").unwrap()[2], 0.625);

        layers.gather(&[1, 0]);
        assert_eq!(layers.get::<f64>("crease"), Some(&[0.5, 0.0][..]));
        assert!(layers.remove("crease") && !layers.remove("crease"));
    }
}
