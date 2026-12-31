//! Half-edge mesh kernel: attributes, tags, selections, operations and analysis.

use manifold3d::Manifold;

/// Runs a small boolean operation. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let block = Manifold::cube(2.0, 2.0, 2.0, true);
    let drill = Manifold::cube(1.0, 1.0, 4.0, true);
    let result = &block - &drill;
    result.status().map_err(|e| format!("Manifold: {e}"))?;
    let volume = result.volume();
    if (volume - 6.0).abs() < 1e-9 {
        Ok("Manifold".to_owned())
    } else {
        Err(format!("Manifold returned volume {volume} instead of 6"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
