//! Safe, offline local image preview for Markdown review.
//!
//! Renders local raster images (PNG, JPEG, GIF, WebP, BMP) and basic local
//! SVGs directly into terminal cells using Unicode half blocks (`▀`), with a
//! monochrome shade-block fallback for basic/NO_COLOR themes. Never performs
//! network requests or spawns external programs.
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use image::{ImageFormat, ImageReader, Limits, RgbaImage, imageops::FilterType};
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    io::Cursor,
    path::{Path, PathBuf},
};

const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_SVG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 8192;
const MAX_PREVIEW_COLS: usize = 96;
const MAX_PREVIEW_ROWS: usize = 24;
/// Distinct local files one document may read for previews; repeats of the
/// same file reuse the first result and do not count.
const MAX_IMAGES_PER_DOCUMENT: usize = 64;
/// Total bytes of local image files one document may read for previews.
const MAX_IMAGE_BYTES_PER_DOCUMENT: u64 = 64 * 1024 * 1024;

/// Per-render budget and cache for local image previews, so a document that
/// references many (or the same large) images stays bounded.
#[derive(Default)]
pub(super) struct ImageBudget {
    files: usize,
    bytes: u64,
    cache: HashMap<PathBuf, RenderedImage>,
    inline_cache: HashMap<(u64, usize), RenderedImage>,
}

#[derive(Clone)]
pub(super) struct RenderedImage {
    pub badge: String,
    pub rows: Vec<Line<'static>>,
    pub note: Option<String>,
}

fn label<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}

fn is_remote_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.starts_with("//") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
}

fn strip_query_fragment(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    &url[..end]
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Unresolved {
    /// A relative path in a document that has no folder yet.
    Unsaved,
    /// A UNC, device or `file://host` path: opening it could contact another
    /// machine (on Windows, SMB sends the user's NTLM credentials).
    Network,
}

/// Two leading separators (`//`, `\\`, `/\`, `\/`) start a UNC or device path
/// on Windows; reject them on every platform so behavior is the same.
fn is_network_path(path: &str) -> bool {
    let mut chars = path.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

fn resolve_local_path(dest_url: &str, doc_path: Option<&Path>) -> Result<PathBuf, Unresolved> {
    let cleaned = strip_query_fragment(dest_url.trim());
    let cleaned = cleaned
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(cleaned);
    let decoded = percent_decode(cleaned);
    let path = match decoded.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file://") => {
            // file:///path and file://localhost/path are local; any other
            // host names a remote share.
            let rest = &decoded[7..];
            let host_end = rest.find(['/', '\\']).unwrap_or(rest.len());
            let host = &rest[..host_end];
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return Err(Unresolved::Network);
            }
            let path = &rest[host_end..];
            // file:///C:/dir/a.png names a drive path on Windows.
            match path.get(1..3) {
                Some(drive) if drive.ends_with(':') && path.as_bytes()[1].is_ascii_alphabetic() => {
                    path[1..].to_string()
                }
                _ => path.to_string(),
            }
        }
        _ => decoded,
    };
    if is_network_path(&path) {
        return Err(Unresolved::Network);
    }
    let candidate = PathBuf::from(&path);
    if candidate.is_absolute() {
        return Ok(candidate);
    }
    if let Some(base) = doc_path.and_then(Path::parent) {
        return Ok(base.join(&candidate));
    }
    Err(Unresolved::Unsaved)
}

fn remote_image(locale: Locale) -> RenderedImage {
    RenderedImage {
        badge: label(locale, "IMAGE · REMOTE", "ẢNH · TỪ XA").into(),
        rows: vec![],
        note: Some(
            label(
                locale,
                "Remote URL is not fetched offline; link kept in card.",
                "Không tải ảnh từ xa khi ngoại tuyến; đường dẫn được giữ nguyên.",
            )
            .into(),
        ),
    }
}

pub(super) fn render_image(
    dest_url: &str,
    doc_path: Option<&Path>,
    max_width: usize,
    theme: Theme,
    locale: Locale,
    budget: &mut ImageBudget,
) -> RenderedImage {
    let trimmed = dest_url.trim();
    if trimmed
        .get(..11)
        .is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
    {
        let mut hasher = DefaultHasher::new();
        trimmed.hash(&mut hasher);
        let key = (hasher.finish(), trimmed.len());
        if let Some(cached) = budget.inline_cache.get(&key) {
            return cached.clone();
        }
        let rendered = render_data_image(trimmed, max_width, theme, locale, budget);
        budget.inline_cache.insert(key, rendered.clone());
        return rendered;
    }

    if is_remote_url(trimmed) {
        return remote_image(locale);
    }

    let resolved = match resolve_local_path(trimmed, doc_path) {
        Ok(path) => path,
        Err(Unresolved::Network) => return remote_image(locale),
        Err(Unresolved::Unsaved) => {
            return RenderedImage {
                badge: label(locale, "IMAGE · RELATIVE", "ẢNH · TƯƠNG ĐỐI").into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Save or open the Markdown file from disk to resolve relative image paths.",
                        "Lưu hoặc mở file Markdown từ đĩa để phân giải đường dẫn ảnh tương đối.",
                    )
                    .into(),
                ),
            };
        }
    };

    if let Some(cached) = budget.cache.get(&resolved) {
        return cached.clone();
    }
    let rendered = render_local(&resolved, max_width, theme, locale, budget);
    budget.cache.insert(resolved, rendered.clone());
    rendered
}

fn decode_base64(input: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() / 4).saturating_mul(3).min(max_bytes));
    let mut buf = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            pad += 1;
            buf[count] = 0;
            count += 1;
        } else {
            if pad > 0 {
                return None;
            }
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' | b'-' => 62,
                b'/' | b'_' => 63,
                _ => return None,
            };
            buf[count] = val;
            count += 1;
        }
        if count == 4 {
            let n = ((buf[0] as u32) << 18)
                | ((buf[1] as u32) << 12)
                | ((buf[2] as u32) << 6)
                | (buf[3] as u32);
            let emit = match pad {
                0 => 3,
                1 => 2,
                2 => 1,
                _ => return None,
            };
            if out.len() + emit > max_bytes {
                return None;
            }
            out.push(((n >> 16) & 0xff) as u8);
            if emit >= 2 {
                out.push(((n >> 8) & 0xff) as u8);
            }
            if emit == 3 {
                out.push((n & 0xff) as u8);
            }
            count = 0;
            pad = 0;
        }
    }
    if count != 0 {
        // Tolerate unpadded trailing 2 or 3 base64 chars.
        if count == 1 || pad > 0 {
            return None;
        }
        let n = ((buf[0] as u32) << 18)
            | ((buf[1] as u32) << 12)
            | ((buf[2] as u32) << 6)
            | (buf[3] as u32);
        let emit = if count == 2 { 1 } else { 2 };
        if out.len() + emit > max_bytes {
            return None;
        }
        out.push(((n >> 16) & 0xff) as u8);
        if emit == 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
    }
    Some(out)
}

fn render_data_image(
    url: &str,
    max_width: usize,
    theme: Theme,
    locale: Locale,
    budget: &mut ImageBudget,
) -> RenderedImage {
    let Some((header, payload)) = url.split_once(',') else {
        return RenderedImage {
            badge: label(locale, "IMAGE · INVALID DATA URI", "ẢNH · DATA URI LỖI").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "Embedded data URI is missing a comma separator.",
                    "Chuỗi ảnh nhúng thiếu dấu phẩy phân tách dữ liệu.",
                )
                .into(),
            ),
        };
    };
    let meta_str = header.get(5..).unwrap_or("").to_ascii_lowercase();
    let mut parts = meta_str.split(';');
    let mime = parts.next().unwrap_or("");
    let is_base64 = parts.any(|p| p.trim() == "base64");
    let is_svg = mime == "image/svg+xml";
    let supported_raster = matches!(
        mime,
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/bmp"
    );
    if !is_svg && !supported_raster {
        return RenderedImage {
            badge: label(locale, "IMAGE · UNSUPPORTED", "ẢNH · CHƯA HỖ TRỢ").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "Unsupported inline image MIME type (supports PNG, JPEG, GIF, WebP, BMP, SVG).",
                    "Loại ảnh nhúng chưa được hỗ trợ (hỗ trợ PNG, JPEG, GIF, WebP, BMP, SVG).",
                )
                .into(),
            ),
        };
    }

    let limit = if is_svg {
        MAX_SVG_BYTES
    } else {
        MAX_IMAGE_BYTES
    };
    let est_bytes = if is_base64 {
        (payload.len() as u64 / 4).saturating_mul(3)
    } else {
        payload.len() as u64
    };
    if est_bytes > limit {
        return RenderedImage {
            badge: label(locale, "IMAGE · TOO LARGE", "ẢNH · QUÁ LỚN").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "Embedded image exceeds the offline preview size limit.",
                    "Ảnh nhúng vượt quá giới hạn dung lượng xem trước.",
                )
                .into(),
            ),
        };
    }
    if budget.files >= MAX_IMAGES_PER_DOCUMENT
        || budget.bytes.saturating_add(est_bytes) > MAX_IMAGE_BYTES_PER_DOCUMENT
    {
        return RenderedImage {
            badge: label(locale, "IMAGE · LIMIT", "ẢNH · GIỚI HẠN").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "This document already previews 64 images or 64 MiB; later images are not read.",
                    "Tài liệu đã xem trước 64 ảnh hoặc 64 MiB; các ảnh sau không được đọc.",
                )
                .into(),
            ),
        };
    }

    let bytes = if is_base64 {
        match decode_base64(payload, limit as usize) {
            Some(b) => b,
            None => {
                return RenderedImage {
                    badge: label(locale, "IMAGE · BAD BASE64", "ẢNH · BASE64 LỖI").into(),
                    rows: vec![],
                    note: Some(
                        label(
                            locale,
                            "Embedded base64 image payload could not be decoded.",
                            "Không thể giải mã dữ liệu ảnh base64 nhúng.",
                        )
                        .into(),
                    ),
                };
            }
        }
    } else if is_svg {
        percent_decode(payload).into_bytes()
    } else {
        return RenderedImage {
            badge: label(locale, "IMAGE · UNSUPPORTED", "ẢNH · CHƯA HỖ TRỢ").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "Inline raster images must be base64-encoded.",
                    "Ảnh raster nhúng cần được mã hóa dạng base64.",
                )
                .into(),
            ),
        };
    };

    budget.files += 1;
    budget.bytes = budget.bytes.saturating_add(bytes.len() as u64);

    let mut rendered = if is_svg {
        match String::from_utf8(bytes) {
            Ok(svg) => render_svg_text(&svg, max_width, theme, locale),
            Err(_) => RenderedImage {
                badge: "SVG · ERROR".into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Inline SVG is not valid UTF-8.",
                        "SVG nhúng không phải UTF-8 hợp lệ.",
                    )
                    .into(),
                ),
            },
        }
    } else {
        render_raster_bytes(&bytes, max_width, theme, locale)
    };
    rendered.badge = format!("{} · {}", rendered.badge, label(locale, "INLINE", "NHÚNG"));
    rendered
}

fn render_local(
    resolved: &Path,
    max_width: usize,
    theme: Theme,
    locale: Locale,
    budget: &mut ImageBudget,
) -> RenderedImage {
    let meta = match fs::metadata(resolved) {
        Ok(m) if m.is_file() => m,
        Ok(_) => {
            return RenderedImage {
                badge: label(locale, "IMAGE · UNREADABLE", "ẢNH · KHÔNG ĐỌC ĐƯỢC").into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Target path is not a regular file.",
                        "Đường dẫn đích không phải là tệp thông thường.",
                    )
                    .into(),
                ),
            };
        }
        Err(_) => {
            return RenderedImage {
                badge: label(locale, "IMAGE · NOT FOUND", "ẢNH · KHÔNG TÌM THẤY").into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Local image file was not found.",
                        "Không tìm thấy tệp ảnh cục bộ.",
                    )
                    .into(),
                ),
            };
        }
    };

    if budget.files >= MAX_IMAGES_PER_DOCUMENT
        || budget.bytes.saturating_add(meta.len()) > MAX_IMAGE_BYTES_PER_DOCUMENT
    {
        return RenderedImage {
            badge: label(locale, "IMAGE · LIMIT", "ẢNH · GIỚI HẠN").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "This document already previews 64 images or 64 MiB; later images are not read.",
                    "Tài liệu đã xem trước 64 ảnh hoặc 64 MiB; các ảnh sau không được đọc.",
                )
                .into(),
            ),
        };
    }

    let is_svg = resolved
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    if is_svg {
        if meta.len() > MAX_SVG_BYTES {
            return RenderedImage {
                badge: "SVG · >2 MiB".into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "SVG exceeds 2 MiB preview limit.",
                        "Tệp SVG vượt giới hạn xem trước 2 MiB.",
                    )
                    .into(),
                ),
            };
        }
        budget.files += 1;
        budget.bytes += meta.len();
        return render_svg(resolved, max_width, theme, locale);
    }

    if meta.len() > MAX_IMAGE_BYTES {
        return RenderedImage {
            badge: label(locale, "IMAGE · >10 MiB", "ẢNH · >10 MiB").into(),
            rows: vec![],
            note: Some(
                label(
                    locale,
                    "Image exceeds 10 MiB preview limit.",
                    "Ảnh vượt giới hạn xem trước 10 MiB.",
                )
                .into(),
            ),
        };
    }

    budget.files += 1;
    budget.bytes += meta.len();
    let bytes = match fs::read(resolved) {
        Ok(b) => b,
        Err(_) => {
            return RenderedImage {
                badge: label(locale, "IMAGE · ERROR", "ẢNH · LỖI ĐỌC").into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Could not read local image file.",
                        "Không thể đọc tệp ảnh cục bộ.",
                    )
                    .into(),
                ),
            };
        }
    };

    render_raster_bytes(&bytes, max_width, theme, locale)
}

fn format_label(format: Option<ImageFormat>) -> &'static str {
    match format {
        Some(ImageFormat::Png) => "PNG",
        Some(ImageFormat::Jpeg) => "JPEG",
        Some(ImageFormat::Gif) => "GIF",
        Some(ImageFormat::WebP) => "WEBP",
        Some(ImageFormat::Bmp) => "BMP",
        _ => "IMAGE",
    }
}

fn render_raster_bytes(
    bytes: &[u8],
    max_width: usize,
    theme: Theme,
    locale: Locale,
) -> RenderedImage {
    let mut reader = match ImageReader::new(Cursor::new(bytes)).with_guessed_format() {
        Ok(r) => r,
        Err(_) => {
            return RenderedImage {
                badge: label(locale, "IMAGE · UNSUPPORTED", "ẢNH · CHƯA HỖ TRỢ").into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Unrecognized image format (supports PNG, JPEG, GIF, WebP, BMP, SVG).",
                        "Định dạng ảnh chưa nhận dạng được (hỗ trợ PNG, JPEG, GIF, WebP, BMP, SVG).",
                    )
                    .into(),
                ),
            };
        }
    };
    let format = reader.format();
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);

    let decoded = match reader.decode() {
        Ok(img) => img,
        Err(err) => {
            return RenderedImage {
                badge: format!("{} · {}", format_label(format), label(locale, "ERR", "LỖI")),
                rows: vec![],
                note: Some(clipped(&safe(&err.to_string()), 160)),
            };
        }
    };

    let (orig_w, orig_h) = (decoded.width(), decoded.height());
    let badge = format!(
        "{} · {}×{} · {}",
        label(locale, "IMAGE", "ẢNH"),
        orig_w,
        orig_h,
        format_label(format)
    );
    if max_width < 4 || orig_w == 0 || orig_h == 0 {
        return RenderedImage {
            badge,
            rows: vec![],
            note: None,
        };
    }

    let (target_w, target_h) = fit_dimensions(orig_w, orig_h, max_width);
    let rgba = if target_w == orig_w && target_h == orig_h {
        decoded.to_rgba8()
    } else {
        decoded
            .resize_exact(target_w, target_h, FilterType::Triangle)
            .to_rgba8()
    };
    let rows = rgba_to_lines(&rgba, theme);
    RenderedImage {
        badge,
        rows,
        note: None,
    }
}

fn fit_dimensions(orig_w: u32, orig_h: u32, max_width: usize) -> (u32, u32) {
    let max_cols = max_width.clamp(2, MAX_PREVIEW_COLS) as f64;
    let max_px_h = (MAX_PREVIEW_ROWS * 2) as f64;
    let w = orig_w as f64;
    let h = orig_h as f64;
    let scale = (max_cols / w).min(max_px_h / h).min(1.0);
    let tw = (w * scale).round().max(2.0) as u32;
    let mut th = (h * scale).round().max(2.0) as u32;
    if !th.is_multiple_of(2) {
        th = (th + 1).min(MAX_PREVIEW_ROWS as u32 * 2);
    }
    (tw, th.max(2))
}

fn blend_over(pixel: [u8; 4], bg: (u8, u8, u8)) -> (u8, u8, u8) {
    let a = pixel[3] as u16;
    if a == 255 {
        return (pixel[0], pixel[1], pixel[2]);
    }
    if a == 0 {
        return bg;
    }
    let inv = 255 - a;
    let r = (pixel[0] as u16 * a + bg.0 as u16 * inv) / 255;
    let g = (pixel[1] as u16 * a + bg.1 as u16 * inv) / 255;
    let b = (pixel[2] as u16 * a + bg.2 as u16 * inv) / 255;
    (r as u8, g as u8, b as u8)
}

fn bg_rgb(theme: Theme) -> (u8, u8, u8) {
    match theme.raised {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (22, 32, 49),
    }
}

fn luminance(rgb: (u8, u8, u8)) -> u8 {
    ((rgb.0 as u32 * 299 + rgb.1 as u32 * 587 + rgb.2 as u32 * 114) / 1000) as u8
}

fn rgba_to_lines(rgba: &RgbaImage, theme: Theme) -> Vec<Line<'static>> {
    let basic = !matches!(theme.raised, Color::Rgb(_, _, _));
    let bg = bg_rgb(theme);
    let (w, h) = (rgba.width(), rgba.height());
    let mut lines = Vec::with_capacity((h as usize).div_ceil(2));
    let mut y = 0;
    while y < h {
        let mut spans: Vec<Span<'static>> = Vec::new();
        for x in 0..w {
            let top = blend_over(rgba.get_pixel(x, y).0, bg);
            let bottom = if y + 1 < h {
                blend_over(rgba.get_pixel(x, y + 1).0, bg)
            } else {
                bg
            };
            let (ch, style) = if basic {
                let lum = ((luminance(top) as u16 + luminance(bottom) as u16) / 2) as u8;
                let ch = match lum {
                    0..=50 => ' ',
                    51..=101 => '░',
                    102..=152 => '▒',
                    153..=203 => '▓',
                    _ => '█',
                };
                (ch, Style::default().fg(theme.text).bg(theme.raised))
            } else {
                (
                    '▀',
                    Style::default()
                        .fg(Color::Rgb(top.0, top.1, top.2))
                        .bg(Color::Rgb(bottom.0, bottom.1, bottom.2)),
                )
            };
            if let Some(last) = spans.last_mut().filter(|s| s.style == style) {
                last.content.to_mut().push(ch);
            } else {
                spans.push(Span::styled(ch.to_string(), style));
            }
        }
        lines.push(Line::from(spans));
        y += 2;
    }
    lines
}

/// Basic offline SVG inspection and primitive rasterizer (`<rect>`, `<circle>`,
/// `<ellipse>`, `<line>`, `<polygon>`, `<polyline>`). Complex path-only SVGs
/// still display dimensions and element metadata safely.
fn render_svg(path: &Path, max_width: usize, theme: Theme, locale: Locale) -> RenderedImage {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            return RenderedImage {
                badge: "SVG · ERROR".into(),
                rows: vec![],
                note: Some(
                    label(
                        locale,
                        "Could not read local SVG file as UTF-8.",
                        "Không thể đọc tệp SVG cục bộ dạng UTF-8.",
                    )
                    .into(),
                ),
            };
        }
    };
    render_svg_text(&text, max_width, theme, locale)
}

fn parse_svg_points(raw: &str) -> Vec<(f64, f64)> {
    let nums: Vec<f64> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .take(512)
        .collect();
    nums.as_chunks::<2>()
        .0
        .iter()
        .map(|&[x, y]| (x, y))
        .collect()
}

fn render_svg_text(text: &str, max_width: usize, theme: Theme, locale: Locale) -> RenderedImage {
    use quick_xml::events::Event as Xml;
    let mut reader = quick_xml::Reader::from_str(text);
    let mut vb: Option<(f64, f64, f64, f64)> = None;
    let mut svg_w: Option<f64> = None;
    let mut svg_h: Option<f64> = None;
    let mut shapes = Vec::new();
    let mut path_count = 0usize;
    let mut total_elements = 0usize;
    let mut in_title = false;
    let mut svg_title = String::new();

    loop {
        let event = reader.read_event();
        match event {
            Ok(Xml::Eof) => break,
            Ok(Xml::Start(ref e)) | Ok(Xml::Empty(ref e)) => {
                let is_empty_tag = matches!(event, Ok(Xml::Empty(_)));
                total_elements += 1;
                if total_elements > 4096 {
                    break;
                }
                let tag = e.name().as_ref().to_string();
                let local = tag.rsplit(':').next().unwrap_or(&tag);
                let mut attrs = std::collections::HashMap::new();
                for attr in e.attributes().flatten() {
                    let k = attr.key.as_ref().to_string();
                    if let Ok(v) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0) {
                        attrs.insert(k, v.into_owned());
                    }
                }
                match local {
                    "title" if !is_empty_tag => in_title = true,
                    "svg" => {
                        if let Some(v) = attrs.get("viewBox") {
                            let nums: Vec<f64> = v
                                .split(|c: char| c.is_whitespace() || c == ',')
                                .filter(|s| !s.is_empty())
                                .filter_map(|s| s.parse().ok())
                                .collect();
                            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                                vb = Some((nums[0], nums[1], nums[2], nums[3]));
                            }
                        }
                        svg_w = attrs.get("width").and_then(|s| parse_svg_num(s));
                        svg_h = attrs.get("height").and_then(|s| parse_svg_num(s));
                    }
                    "rect" => {
                        if let (Some(w), Some(h)) = (
                            attrs.get("width").and_then(|s| parse_svg_num(s)),
                            attrs.get("height").and_then(|s| parse_svg_num(s)),
                        ) {
                            let x = attrs.get("x").and_then(|s| parse_svg_num(s)).unwrap_or(0.0);
                            let y = attrs.get("y").and_then(|s| parse_svg_num(s)).unwrap_or(0.0);
                            let color = svg_color(&attrs, theme);
                            shapes.push(SvgShape::Rect(x, y, w, h, color));
                        }
                    }
                    "circle" => {
                        if let Some(r) = attrs.get("r").and_then(|s| parse_svg_num(s)) {
                            let cx = attrs
                                .get("cx")
                                .and_then(|s| parse_svg_num(s))
                                .unwrap_or(0.0);
                            let cy = attrs
                                .get("cy")
                                .and_then(|s| parse_svg_num(s))
                                .unwrap_or(0.0);
                            let color = svg_color(&attrs, theme);
                            shapes.push(SvgShape::Ellipse(cx, cy, r, r, color));
                        }
                    }
                    "ellipse" => {
                        if let (Some(rx), Some(ry)) = (
                            attrs.get("rx").and_then(|s| parse_svg_num(s)),
                            attrs.get("ry").and_then(|s| parse_svg_num(s)),
                        ) {
                            let cx = attrs
                                .get("cx")
                                .and_then(|s| parse_svg_num(s))
                                .unwrap_or(0.0);
                            let cy = attrs
                                .get("cy")
                                .and_then(|s| parse_svg_num(s))
                                .unwrap_or(0.0);
                            let color = svg_color(&attrs, theme);
                            shapes.push(SvgShape::Ellipse(cx, cy, rx, ry, color));
                        }
                    }
                    "line" => {
                        if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                            attrs.get("x1").and_then(|s| parse_svg_num(s)),
                            attrs.get("y1").and_then(|s| parse_svg_num(s)),
                            attrs.get("x2").and_then(|s| parse_svg_num(s)),
                            attrs.get("y2").and_then(|s| parse_svg_num(s)),
                        ) {
                            let color = svg_stroke_or_fill(&attrs, theme);
                            shapes.push(SvgShape::Line(x1, y1, x2, y2, color));
                        }
                    }
                    "polygon" => {
                        if let Some(pts_raw) = attrs.get("points") {
                            let pts = parse_svg_points(pts_raw);
                            if pts.len() >= 3 {
                                let color = svg_color(&attrs, theme);
                                shapes.push(SvgShape::Polygon(pts, color));
                            }
                        }
                    }
                    "polyline" => {
                        if let Some(pts_raw) = attrs.get("points") {
                            let pts = parse_svg_points(pts_raw);
                            if pts.len() >= 2 {
                                let color = svg_stroke_or_fill(&attrs, theme);
                                for seg in pts.windows(2) {
                                    shapes.push(SvgShape::Line(
                                        seg[0].0, seg[0].1, seg[1].0, seg[1].1, color,
                                    ));
                                }
                            }
                        }
                    }
                    "path" => path_count += 1,
                    _ => {}
                }
            }
            Ok(Xml::Text(ref e)) if in_title && svg_title.is_empty() => {
                let t = e.as_ref().trim();
                if !t.is_empty() {
                    svg_title = clipped(&safe(t), 80);
                }
            }
            Ok(Xml::End(_)) => {
                in_title = false;
            }
            Err(_) => {
                return RenderedImage {
                    badge: "SVG · INVALID XML".into(),
                    rows: vec![],
                    note: Some(
                        label(
                            locale,
                            "SVG file is not well-formed XML.",
                            "Tệp SVG không đúng cú pháp XML.",
                        )
                        .into(),
                    ),
                };
            }
            _ => {}
        }
    }

    let (vx, vy, vw, vh) = vb.unwrap_or((0.0, 0.0, svg_w.unwrap_or(100.0), svg_h.unwrap_or(100.0)));
    let badge = format!(
        "{} · {:.0}×{:.0} · SVG",
        label(locale, "IMAGE", "ẢNH"),
        svg_w.unwrap_or(vw),
        svg_h.unwrap_or(vh)
    );

    if shapes.is_empty() || max_width < 6 || vw <= 0.0 || vh <= 0.0 {
        let mut note = if locale == Locale::Vi {
            format!("Vector SVG ({total_elements} phần tử, {path_count} path).")
        } else {
            format!("Vector SVG ({total_elements} elements, {path_count} paths).")
        };
        if !svg_title.is_empty() {
            note = format!("{svg_title} · {note}");
        }
        return RenderedImage {
            badge,
            rows: vec![],
            note: Some(note),
        };
    }

    let (tw, th) = fit_dimensions(
        vw.round().max(1.0) as u32,
        vh.round().max(1.0) as u32,
        max_width,
    );
    let mut canvas = RgbaImage::from_pixel(tw, th, image::Rgba([0, 0, 0, 0]));
    let sx = tw as f64 / vw;
    let sy = th as f64 / vh;

    for shape in shapes {
        match shape {
            SvgShape::Rect(x, y, w, h, color) => {
                let x0 = ((x - vx) * sx).floor().max(0.0) as u32;
                let y0 = ((y - vy) * sy).floor().max(0.0) as u32;
                let x1 = (((x + w) - vx) * sx).ceil().clamp(0.0, tw as f64) as u32;
                let y1 = (((y + h) - vy) * sy).ceil().clamp(0.0, th as f64) as u32;
                for py in y0..y1 {
                    for px in x0..x1 {
                        canvas.put_pixel(px, py, image::Rgba(color));
                    }
                }
            }
            SvgShape::Ellipse(cx, cy, rx, ry, color) => {
                if rx <= 0.0 || ry <= 0.0 {
                    continue;
                }
                for py in 0..th {
                    let wy = vy + (py as f64 + 0.5) / sy;
                    let dy = (wy - cy) / ry;
                    if dy.abs() > 1.0 {
                        continue;
                    }
                    for px in 0..tw {
                        let wx = vx + (px as f64 + 0.5) / sx;
                        let dx = (wx - cx) / rx;
                        if dx * dx + dy * dy <= 1.0 {
                            canvas.put_pixel(px, py, image::Rgba(color));
                        }
                    }
                }
            }
            SvgShape::Line(x1, y1, x2, y2, color) => {
                let px1 = (x1 - vx) * sx;
                let py1 = (y1 - vy) * sy;
                let px2 = (x2 - vx) * sx;
                let py2 = (y2 - vy) * sy;
                let steps = (px2 - px1).abs().max((py2 - py1).abs()).ceil().max(1.0) as u32;
                for step in 0..=steps {
                    let t = step as f64 / steps as f64;
                    let px = (px1 + (px2 - px1) * t).round() as i64;
                    let py = (py1 + (py2 - py1) * t).round() as i64;
                    if px >= 0 && px < tw as i64 && py >= 0 && py < th as i64 {
                        canvas.put_pixel(px as u32, py as u32, image::Rgba(color));
                    }
                }
            }
            SvgShape::Polygon(pts, color) => {
                // Even-odd scanline rasterization over the bounded canvas.
                let n = pts.len();
                for py in 0..th {
                    let wy = vy + (py as f64 + 0.5) / sy;
                    let mut xs = Vec::new();
                    for i in 0..n {
                        let (x1, y1) = pts[i];
                        let (x2, y2) = pts[(i + 1) % n];
                        if (y1 <= wy && y2 > wy) || (y2 <= wy && y1 > wy) {
                            let x = x1 + (wy - y1) * (x2 - x1) / (y2 - y1);
                            xs.push(x);
                        }
                    }
                    xs.sort_by(|a, b| a.total_cmp(b));
                    for &[x_lo, x_hi] in xs.as_chunks::<2>().0 {
                        let x0 = ((x_lo - vx) * sx).floor().clamp(0.0, tw as f64) as u32;
                        let x1 = ((x_hi - vx) * sx).ceil().clamp(0.0, tw as f64) as u32;
                        for px in x0..x1 {
                            canvas.put_pixel(px, py, image::Rgba(color));
                        }
                    }
                }
            }
        }
    }

    let note = match (svg_title.is_empty(), path_count > 0) {
        (false, true) => Some(if locale == Locale::Vi {
            format!(
                "{svg_title} · Xem trước hình cơ bản ({path_count} path phức tạp giữ trong nguồn)."
            )
        } else {
            format!(
                "{svg_title} · Basic shape preview ({path_count} complex paths remain in source)."
            )
        }),
        (false, false) => Some(svg_title),
        (true, true) => Some(if locale == Locale::Vi {
            format!("Xem trước hình cơ bản ({path_count} path phức tạp giữ trong nguồn).")
        } else {
            format!("Basic shape preview ({path_count} complex paths remain in source).")
        }),
        (true, false) => None,
    };

    RenderedImage {
        badge,
        rows: rgba_to_lines(&canvas, theme),
        note,
    }
}

enum SvgShape {
    Rect(f64, f64, f64, f64, [u8; 4]),
    Ellipse(f64, f64, f64, f64, [u8; 4]),
    Line(f64, f64, f64, f64, [u8; 4]),
    Polygon(Vec<(f64, f64)>, [u8; 4]),
}

fn parse_svg_num(s: &str) -> Option<f64> {
    let trimmed = s
        .trim()
        .trim_end_matches("px")
        .trim_end_matches("pt")
        .trim_end_matches("em");
    trimmed.parse().ok()
}

fn svg_color(attrs: &std::collections::HashMap<String, String>, theme: Theme) -> [u8; 4] {
    if let Some(fill) = attrs.get("fill")
        && let Some(c) = parse_color(fill)
    {
        return c;
    }
    if let Some(stroke) = attrs.get("stroke")
        && let Some(c) = parse_color(stroke)
    {
        return c;
    }
    match theme.accent {
        Color::Rgb(r, g, b) => [r, g, b, 255],
        _ => [134, 211, 138, 255],
    }
}

fn svg_stroke_or_fill(attrs: &std::collections::HashMap<String, String>, theme: Theme) -> [u8; 4] {
    if let Some(stroke) = attrs.get("stroke")
        && let Some(c) = parse_color(stroke)
    {
        return c;
    }
    svg_color(attrs, theme)
}

fn parse_color(raw: &str) -> Option<[u8; 4]> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Some([0, 0, 0, 0]);
    }
    if let Some(hex_str) = s.strip_prefix('#') {
        let bytes = hex_str.as_bytes();
        if bytes.len() == 3 {
            let r = hex(bytes[0])? * 17;
            let g = hex(bytes[1])? * 17;
            let b = hex(bytes[2])? * 17;
            return Some([r, g, b, 255]);
        }
        if bytes.len() == 6 {
            let r = (hex(bytes[0])? << 4) | hex(bytes[1])?;
            let g = (hex(bytes[2])? << 4) | hex(bytes[3])?;
            let b = (hex(bytes[4])? << 4) | hex(bytes[5])?;
            return Some([r, g, b, 255]);
        }
    }
    if let Some(inner) = s
        .strip_prefix("rgb(")
        .or_else(|| s.strip_prefix("RGB("))
        .and_then(|t| t.strip_suffix(')'))
    {
        let parts: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return Some([parts[0], parts[1], parts[2], 255]);
        }
    }
    match s.to_ascii_lowercase().as_str() {
        "white" => Some([255, 255, 255, 255]),
        "black" => Some([0, 0, 0, 255]),
        "red" | "crimson" => Some([220, 60, 60, 255]),
        "green" => Some([60, 190, 90, 255]),
        "lightgreen" | "lime" => Some([120, 225, 130, 255]),
        "blue" => Some([70, 140, 230, 255]),
        "skyblue" | "cyan" => Some([90, 200, 235, 255]),
        "teal" => Some([55, 165, 165, 255]),
        "navy" | "indigo" => Some([60, 85, 175, 255]),
        "yellow" | "gold" => Some([235, 210, 70, 255]),
        "orange" | "coral" => Some([235, 145, 55, 255]),
        "purple" | "magenta" => Some([175, 95, 220, 255]),
        "pink" => Some([235, 135, 185, 255]),
        "brown" => Some([155, 100, 65, 255]),
        "gray" | "grey" => Some([140, 145, 155, 255]),
        "darkgray" | "darkgrey" => Some([90, 95, 105, 255]),
        "lightgray" | "lightgrey" | "silver" => Some([195, 200, 210, 255]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_and_device_paths_are_never_opened() {
        let doc = Path::new("/docs/readme.md");
        for url in [
            "//host/share/a.png",
            r"\\host\share\a.png",
            r"/\host\share\a.png",
            r"\/host/share/a.png",
            "%2F%2Fhost/share/a.png",
            "%5C%5Chost%5Cshare%5Ca.png",
            r"\\?\UNC\host\share\a.png",
            r"\\.\pipe\name",
            "file://host/share/a.png",
            "FILE://host/share/a.png",
            r"file:///\\host\share\a.png",
            "file:////host/share/a.png",
            "<//host/share/a.png>",
        ] {
            assert_eq!(
                resolve_local_path(url, Some(doc)),
                Err(Unresolved::Network),
                "{url} must be treated as remote"
            );
        }
    }

    #[test]
    fn local_paths_still_resolve() {
        let doc = Path::new("/docs/readme.md");
        let ok = |url| resolve_local_path(url, Some(doc)).unwrap();
        assert_eq!(ok("img/a.png"), Path::new("/docs/img/a.png"));
        assert_eq!(ok("my%20pic.png?v=1#x"), Path::new("/docs/my pic.png"));
        assert_eq!(ok("<a b.png>"), Path::new("/docs/a b.png"));
        assert_eq!(ok("file:///docs/a.png"), Path::new("/docs/a.png"));
        assert_eq!(ok("file://localhost/docs/a.png"), Path::new("/docs/a.png"));
        assert_eq!(
            resolve_local_path("img/a.png", None),
            Err(Unresolved::Unsaved)
        );
    }

    #[test]
    fn remote_badge_is_shown_for_network_paths() {
        let mut budget = ImageBudget::default();
        let rendered = render_image(
            r"\\host\share\a.png",
            Some(Path::new("/docs/readme.md")),
            40,
            Theme::new(false),
            Locale::En,
            &mut budget,
        );
        assert_eq!(rendered.badge, "IMAGE · REMOTE");
        assert_eq!(budget.files, 0);
    }

    #[test]
    fn repeated_images_are_read_once_and_distinct_ones_are_capped() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("doc.md");
        let mut img = RgbaImage::new(4, 2);
        img.fill(200);
        for i in 0..=MAX_IMAGES_PER_DOCUMENT {
            img.save(dir.path().join(format!("{i}.png"))).unwrap();
        }
        let mut budget = ImageBudget::default();
        let theme = Theme::new(false);
        for _ in 0..500 {
            let r = render_image("0.png", Some(&doc), 40, theme, Locale::En, &mut budget);
            assert!(r.badge.contains("PNG"), "{}", r.badge);
        }
        assert_eq!(budget.files, 1, "a repeated image is decoded once");
        for i in 1..MAX_IMAGES_PER_DOCUMENT {
            let r = render_image(
                &format!("{i}.png"),
                Some(&doc),
                40,
                theme,
                Locale::En,
                &mut budget,
            );
            assert!(r.badge.contains("PNG"), "{}", r.badge);
        }
        let over = render_image(
            &format!("{MAX_IMAGES_PER_DOCUMENT}.png"),
            Some(&doc),
            40,
            theme,
            Locale::En,
            &mut budget,
        );
        assert_eq!(over.badge, "IMAGE · LIMIT");
        assert_eq!(budget.files, MAX_IMAGES_PER_DOCUMENT);
    }

    fn test_base64_encode(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn inline_data_image_png_and_svg_render_offline_and_respect_budget() {
        let mut img = RgbaImage::new(8, 4);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([(x * 30) as u8, (y * 60) as u8, 200, 255]);
        }
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();
        let data_png = format!("data:image/png;base64,{}", test_base64_encode(&png_bytes));

        let mut budget = ImageBudget::default();
        let theme = Theme::new(false);
        let first = render_image(&data_png, None, 40, theme, Locale::En, &mut budget);
        assert!(
            first.badge.contains("8×4 · PNG · INLINE"),
            "{}",
            first.badge
        );
        assert!(!first.rows.is_empty());
        assert_eq!(budget.files, 1);

        // Repeat uses cache and does not increment budget.
        let second = render_image(&data_png, None, 40, theme, Locale::En, &mut budget);
        assert_eq!(second.badge, first.badge);
        assert_eq!(budget.files, 1);

        // Inline SVG with <title>, <polygon>, <polyline>, and rgb(...)
        let svg = r#"<svg viewBox="0 0 20 10"><title>Badge</title><polygon points="2,8 10,1 18,8" fill="rgb(40,180,90)"/><polyline points="1,9 10,5 19,9" stroke="gold"/></svg>"#;
        let data_svg = format!(
            "data:image/svg+xml;base64,{}",
            test_base64_encode(svg.as_bytes())
        );
        let rendered_svg = render_image(&data_svg, None, 40, theme, Locale::En, &mut budget);
        assert!(
            rendered_svg.badge.contains("20×10 · SVG · INLINE"),
            "{}",
            rendered_svg.badge
        );
        assert_eq!(rendered_svg.note.as_deref(), Some("Badge"));
        assert!(!rendered_svg.rows.is_empty());
        assert_eq!(budget.files, 2);

        // Non-image data URI stays blocked as remote.
        let non_image = render_image(
            "data:text/plain;base64,SGVsbG8=",
            None,
            40,
            theme,
            Locale::En,
            &mut budget,
        );
        assert_eq!(non_image.badge, "IMAGE · REMOTE");
        assert_eq!(budget.files, 2);

        // Corrupted base64 fails safely.
        let bad = render_image(
            "data:image/png;base64,%%%not-base64%%%",
            None,
            40,
            theme,
            Locale::En,
            &mut budget,
        );
        assert_eq!(bad.badge, "IMAGE · BAD BASE64");
    }
}
