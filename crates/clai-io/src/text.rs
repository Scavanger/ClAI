//! Numbers as text.

/// Writes ten significant digits at most, without trailing zeros.
pub struct Num(pub f64);

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rounded: f64 = format!("{:.9e}", self.0).parse().unwrap_or(self.0);
        // Turns -0 into 0
        write!(f, "{}", rounded + 0.0)
    }
}

/// The next `N` numbers, `None` if there are fewer or one is not finite.
pub fn numbers<'a, const N: usize>(words: impl Iterator<Item = &'a str>) -> Option<[f64; N]> {
    let numbers: Option<Vec<f64>> = words
        .take(N)
        .map(|word| word.parse().ok().filter(|n: &f64| n.is_finite()))
        .collect();
    numbers?.try_into().ok()
}
