//! Card image attachment storage (`%APPDATA%\BoardDesk\attachments\`),
//! pure-Rust PNG encoding (zero extra crates), dynamic sample mockup generation,
//! and unreferenced attachment cleanup on card deletion.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::markdown::BoardDoc;

static ATTACH_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_IMAGE_IMPORT_BYTES: u64 = 25 * 1024 * 1024;
const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

/// Returns `%APPDATA%\BoardDesk\attachments` (respects `APPDATA` env override for isolated QA).
pub fn attachments_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BoardDesk").join("attachments")
}

/// Checks if a file path has a supported image extension.
pub fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| ALLOWED_IMAGE_EXTS.contains(&ext.as_str()))
}

/// Validates and extracts safe `attachments/<filename>` references from a card's `raw_notes`.
pub fn extract_card_attachments(raw_notes: &[String]) -> Vec<String> {
    let mut refs = Vec::new();
    for line in raw_notes {
        let mut search = line.as_str();
        while let Some(img_start) = search.find("![") {
            let after_bang = &search[img_start + 2..];
            let Some(close_br) = after_bang.find("](") else {
                break;
            };
            let after_paren = &after_bang[close_br + 2..];
            let Some(close_paren) = after_paren.find(')') else {
                break;
            };
            let target = after_paren[..close_paren].trim();
            if let Some(normalized) = sanitize_attachment_ref(target)
                && !refs.contains(&normalized)
            {
                refs.push(normalized);
            }
            search = &after_paren[close_paren + 1..];
        }
    }
    refs
}

/// Ensures an attachment reference strictly matches `attachments/<safe_filename>` (blocks traversal).
pub fn sanitize_attachment_ref(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");
    let file_name = normalized.strip_prefix("attachments/")?;
    if file_name.is_empty()
        || file_name.contains('/')
        || file_name.contains('\\')
        || file_name.contains("..")
        || file_name.contains('\0')
        || file_name.starts_with('.')
    {
        return None;
    }
    Some(format!("attachments/{file_name}"))
}

/// Resolves `attachments/<filename>` strictly inside `dir`.
pub fn resolve_attachment_in(dir: &Path, rel_ref: &str) -> Option<PathBuf> {
    let clean = sanitize_attachment_ref(rel_ref)?;
    let file_name = clean.strip_prefix("attachments/")?;
    let path = dir.join(file_name);
    if path.parent() == Some(dir) && path.is_file() {
        Some(path)
    } else {
        None
    }
}

/// Resolves `attachments/<filename>` inside the active `%APPDATA%\BoardDesk\attachments` directory.
pub fn resolve_attachment_path(rel_ref: &str) -> Option<PathBuf> {
    resolve_attachment_in(&attachments_dir(), rel_ref)
}

/// Saves raw image bytes with a validated extension into `%APPDATA%\BoardDesk\attachments\`.
pub fn save_attachment_bytes(bytes: &[u8], prefix: &str, ext: &str) -> Result<String, String> {
    save_attachment_bytes_in(&attachments_dir(), bytes, prefix, ext)
}

pub fn save_attachment_bytes_in(
    dir: &Path,
    bytes: &[u8],
    prefix: &str,
    ext: &str,
) -> Result<String, String> {
    let ext_lc = ext.to_ascii_lowercase();
    if !ALLOWED_IMAGE_EXTS.contains(&ext_lc.as_str()) {
        return Err("Unsupported image file format".into());
    }
    if bytes.len() < 8 || bytes.len() as u64 > MAX_IMAGE_IMPORT_BYTES {
        return Err("Image data is invalid or exceeds 25 MB limit".into());
    }
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create attachments directory: {e}"))?;
    let file_name = make_unique_filename(prefix, &ext_lc);
    let dest = dir.join(&file_name);
    fs::write(&dest, bytes).map_err(|e| format!("Failed to save image attachment: {e}"))?;
    Ok(format!("attachments/{file_name}"))
}

/// Saves PNG bytes into `%APPDATA%\BoardDesk\attachments\` and returns `"attachments/<name>.png"`.
pub fn save_png_attachment(png_bytes: &[u8], prefix: &str) -> Result<String, String> {
    save_attachment_bytes(png_bytes, prefix, "png")
}

#[cfg(test)]
pub fn save_png_attachment_in(dir: &Path, png_bytes: &[u8], prefix: &str) -> Result<String, String> {
    save_attachment_bytes_in(dir, png_bytes, prefix, "png")
}

pub fn max_image_import_bytes() -> u64 {
    MAX_IMAGE_IMPORT_BYTES
}

/// Copies a dropped or selected local image file into `%APPDATA%\BoardDesk\attachments\`.
pub fn import_image_file_attachment(src_path: &Path) -> Result<String, String> {
    import_image_file_attachment_in(&attachments_dir(), src_path)
}

pub fn import_image_file_attachment_in(dir: &Path, src_path: &Path) -> Result<String, String> {
    if !src_path.is_file() {
        return Err(format!("Image file not found: {}", src_path.display()));
    }
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ALLOWED_IMAGE_EXTS.contains(&e.as_str()))
        .ok_or_else(|| "Unsupported image file format".to_string())?;
    let meta = fs::metadata(src_path).map_err(|e| format!("Failed to read image metadata: {e}"))?;
    if meta.len() == 0 || meta.len() > MAX_IMAGE_IMPORT_BYTES {
        return Err("Image file is empty or exceeds 25 MB limit".into());
    }
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create attachments directory: {e}"))?;
    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let file_name = make_unique_filename(stem, &ext);
    let dest = dir.join(&file_name);
    fs::copy(src_path, &dest).map_err(|e| format!("Failed to copy image attachment: {e}"))?;
    Ok(format!("attachments/{file_name}"))
}

/// Removes attachment files referenced by a deleted card if no remaining card in `doc` still uses them.
pub fn cleanup_unreferenced_attachments(deleted_refs: &[String], doc: &BoardDoc) -> usize {
    cleanup_unreferenced_attachments_in(&attachments_dir(), deleted_refs, doc)
}

pub fn cleanup_unreferenced_attachments_in(
    dir: &Path,
    deleted_refs: &[String],
    doc: &BoardDoc,
) -> usize {
    if deleted_refs.is_empty() {
        return 0;
    }
    let mut still_used: HashSet<String> = HashSet::new();
    for col in &doc.columns {
        for card in col.cards() {
            for r in extract_card_attachments(&card.raw_notes) {
                still_used.insert(r);
            }
        }
    }
    let mut removed = 0usize;
    for r in deleted_refs {
        if still_used.contains(r) {
            continue;
        }
        if let Some(path) = resolve_attachment_in(dir, r)
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

fn make_unique_filename(prefix: &str, ext: &str) -> String {
    let clean_prefix: String = prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(28)
        .collect();
    let trimmed = clean_prefix.trim_matches('-');
    let base = if trimmed.is_empty() { "img" } else { trimmed };
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let seq = ATTACH_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{base}-{ts}-{seq}.{ext}")
}

/// Generates a crisp 280x140 Kanban mockup card PNG dynamically (zero bundled assets)
/// and stores it in `%APPDATA%\BoardDesk\attachments\`.
pub fn ensure_sample_mockup_attachment() -> Result<String, String> {
    let dir = attachments_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create attachments directory: {e}"))?;
    let file_name = "sample-mockup.png";
    let dest = dir.join(file_name);
    if !dest.is_file() {
        let png = generate_sample_mockup_png();
        fs::write(&dest, png).map_err(|e| format!("Failed to write sample PNG: {e}"))?;
    }
    Ok(format!("attachments/{file_name}"))
}

/// Synthesizes a 280x140 RGBA UI-mockup illustration and encodes it as a valid PNG.
pub fn generate_sample_mockup_png() -> Vec<u8> {
    let w: u32 = 280;
    let h: u32 = 140;
    let mut rgba = vec![0u8; (w * h * 4) as usize];

    let set_px = |buf: &mut [u8], x: u32, y: u32, r: u8, g: u8, b: u8| {
        if x < w && y < h {
            let i = ((y * w + x) * 4) as usize;
            buf[i] = r;
            buf[i + 1] = g;
            buf[i + 2] = b;
            buf[i + 3] = 255;
        }
    };

    // Subtle dark-slate gradient background
    for y in 0..h {
        for x in 0..w {
            let r = 20 + ((x * 16) / w) as u8;
            let g = 28 + ((y * 18) / h) as u8;
            let b = 46 + (((x + y) * 20) / (w + h)) as u8;
            set_px(&mut rgba, x, y, r, g, b);
        }
    }

    let fill_rect = |buf: &mut [u8], rx: u32, ry: u32, rw: u32, rh: u32, col: (u8, u8, u8)| {
        for y in ry..(ry + rh).min(h) {
            for x in rx..(rx + rw).min(w) {
                set_px(buf, x, y, col.0, col.1, col.2);
            }
        }
    };

    // Top bar inside miniature board mockup
    fill_rect(&mut rgba, 10, 10, 260, 18, (30, 41, 59));
    fill_rect(&mut rgba, 18, 16, 44, 6, (56, 189, 248));
    fill_rect(&mut rgba, 232, 15, 30, 8, (74, 222, 128));

    // Three miniature Kanban columns
    let cols = [(10, (56, 189, 248)), (98, (251, 191, 36)), (186, (74, 222, 128))];
    for (cx, dot_col) in cols {
        fill_rect(&mut rgba, cx, 34, 82, 96, (25, 32, 46));
        fill_rect(&mut rgba, cx + 8, 41, 8, 8, dot_col);
        fill_rect(&mut rgba, cx + 20, 42, 34, 6, (203, 213, 225));
        // Card 1
        fill_rect(&mut rgba, cx + 6, 56, 70, 28, (38, 47, 65));
        fill_rect(&mut rgba, cx + 6, 56, 3, 28, dot_col);
        fill_rect(&mut rgba, cx + 14, 63, 46, 5, (226, 232, 240));
        fill_rect(&mut rgba, cx + 14, 72, 30, 4, (148, 163, 184));
        // Card 2
        fill_rect(&mut rgba, cx + 6, 90, 70, 28, (38, 47, 65));
        fill_rect(&mut rgba, cx + 14, 97, 40, 5, (226, 232, 240));
        fill_rect(&mut rgba, cx + 14, 106, 24, 4, dot_col);
    }

    encode_rgba_to_png(w, h, &rgba)
}

/// Pure-Rust PNG encoder (uncompressed zlib stored blocks, zero extra crates).
pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    debug_assert_eq!(rgba.len(), expected);

    // Build filtered scanlines (filter type 0 = None per row).
    let row_len = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_len + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0u8);
        raw.extend_from_slice(&rgba[y * row_len..(y + 1) * row_len]);
    }

    // Wrap raw scanlines in valid zlib stream using uncompressed stored blocks (RFC 1950 + 1951).
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: no dict, check bits valid (0x7801 % 31 == 0)

    let mut pos = 0usize;
    if raw.is_empty() {
        zlib.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    }
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_final = pos + chunk_len >= raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    let adler = adler32(&raw);
    zlib.extend_from_slice(&adler.to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut png, *b"IHDR", &ihdr);
    write_png_chunk(&mut png, *b"IDAT", &zlib);
    write_png_chunk(&mut png, *b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);
    let crc = crc32_chunk(&chunk_type, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_chunk(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_board;

    #[test]
    fn png_encoder_and_attachment_save_resolve_and_cleanup() {
        let dir = std::env::temp_dir().join(format!(
            "boarddesk_attach_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::remove_dir_all(&dir);

        let png = generate_sample_mockup_png();
        assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        let rel = save_png_attachment_in(&dir, &png, "clip").unwrap();
        assert!(rel.starts_with("attachments/clip-"));
        assert!(rel.ends_with(".png"));
        let resolved = resolve_attachment_in(&dir, &rel).unwrap();
        assert!(resolved.is_file());

        // Path traversal rejected
        assert_eq!(sanitize_attachment_ref("attachments/../secret.png"), None);
        assert_eq!(sanitize_attachment_ref("C:\\Windows\\win.ini"), None);

        // Extract from notes
        let notes = vec![format!("  ![Shot]({rel})")];
        assert_eq!(extract_card_attachments(&notes), vec![rel.clone()]);

        // Cleanup skips when still referenced, removes when unreferenced
        let md_still = format!("## Todo\n- [ ] Card A\n  ![Shot]({rel})\n");
        let doc_still = parse_board(&md_still);
        assert_eq!(
            cleanup_unreferenced_attachments_in(&dir, std::slice::from_ref(&rel), &doc_still),
            0
        );
        assert!(resolved.is_file());

        let doc_empty = parse_board("## Todo\n");
        assert_eq!(
            cleanup_unreferenced_attachments_in(&dir, std::slice::from_ref(&rel), &doc_empty),
            1
        );
        assert!(!resolved.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
