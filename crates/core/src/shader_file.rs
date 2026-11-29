//! Bounded validation for mpv shader imports.
use anyhow::Result;
use std::path::Path;

pub const MAX_SHADER_BYTES: u64 = 32 * 1024 * 1024;

/// Validate a user-selected local GLSL hook before applying it to a renderer.
pub fn validate_import(path: &Path) -> Result<()> {
    use std::io::Read;
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    anyhow::ensure!(
        path.is_absolute()
            && (extension.eq_ignore_ascii_case("glsl") || extension.eq_ignore_ascii_case("hook")),
        "Choose an mpv .glsl or .hook file."
    );
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(MAX_SHADER_BYTES + 1)
        .read_to_string(&mut text)?;
    anyhow::ensure!(
        text.len() as u64 <= MAX_SHADER_BYTES,
        "The shader file exceeds 32 MB."
    );
    anyhow::ensure!(
        text.trim_start_matches('\u{feff}')
            .lines()
            .any(|line| line.starts_with("//!HOOK ")),
        "The file does not contain an mpv shader hook."
    );
    Ok(())
}
