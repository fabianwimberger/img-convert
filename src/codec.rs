use crate::files::{is_jpeg, is_jxl};
use crate::settings::OutputFormat;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::image_dimensions;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

pub fn convert(
    src: &Path,
    out_path: &Path,
    short_side: Option<u32>,
    quality: f32,
    format: OutputFormat,
    keep_exif: bool,
) -> Result<(), String> {
    if format == OutputFormat::Jxl
        && is_jpeg(src)
        && command_available("cjxl")
        && let Ok((w, h)) = image_dimensions(src)
        && short_side.is_none_or(|target| w.min(h) <= target)
    {
        return transcode_jpeg_to_jxl(src, out_path, keep_exif);
    }

    let img = resize(open_image(src)?, short_side);
    match format {
        OutputFormat::Jpg => encode_jpeg(&img, out_path, quality)?,
        OutputFormat::Avif => encode_avif(&img, out_path, quality)?,
        OutputFormat::Jxl => encode_jxl(&img, out_path, quality)?,
        OutputFormat::Heic => encode_heic(&img, out_path, quality)?,
    }

    if keep_exif && command_available("exiftool") {
        copy_exif_with_exiftool(src, out_path)?;
    }

    Ok(())
}

pub fn resize(img: DynamicImage, short_side: Option<u32>) -> DynamicImage {
    let Some(short_side) = short_side else {
        return img;
    };

    let (w, h) = (img.width(), img.height());
    let short = w.min(h);
    if short <= short_side {
        return img;
    }

    let scale = short_side as f64 / short as f64;
    let new_w = (w as f64 * scale).round() as u32;
    let new_h = (h as f64 * scale).round() as u32;
    img.resize_exact(new_w, new_h, FilterType::Lanczos3)
}

pub fn command_available(cmd: &str) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(value) = guard.get(cmd).copied() {
            return value;
        }
    }
    let found = locate_command(cmd).is_some();
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(cmd.to_owned(), found);
    found
}

fn locate_command(cmd: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .ok()
            .map(|raw| raw.split(';').map(str::to_owned).collect())
            .unwrap_or_else(|| vec![".EXE".into(), ".CMD".into(), ".BAT".into()])
    } else {
        vec![String::new()]
    };

    for dir in std::env::split_paths(&path) {
        for ext in &exts {
            let candidate = dir.join(format!("{cmd}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn open_image(src: &Path) -> Result<DynamicImage, String> {
    if is_jxl(src) {
        return open_jxl(src);
    }

    decode_upright(src).map_err(|e| format!("decode: {e}"))
}

/// Applies the EXIF orientation to the pixels, since the encoders and several
/// viewers ignore the tag.
fn decode_upright(src: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(src)?.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

fn open_jxl(src: &Path) -> Result<DynamicImage, String> {
    let tmp = TmpFile::new("png");
    let output = Command::new("djxl")
        .arg(src)
        .arg(tmp.path())
        .output()
        .map_err(|e| format!("djxl spawn: {e}"))?;
    if !output.status.success() {
        return Err(command_failure("djxl", output.status, &output.stderr));
    }

    image::open(tmp.path()).map_err(|e| format!("djxl png decode: {e}"))
}

fn copy_exif_with_exiftool(src: &Path, dst: &Path) -> Result<(), String> {
    let output = Command::new("exiftool")
        .arg("-TagsFromFile")
        .arg(src)
        .arg("-all:all")
        // the pixels are already upright, the embedded thumbnail is not
        .arg("--Orientation")
        .arg("--ThumbnailImage")
        .arg("-overwrite_original")
        .arg(dst)
        .output()
        .map_err(|e| format!("exiftool spawn: {e}"))?;
    if !output.status.success() {
        return Err(command_failure("exiftool", output.status, &output.stderr));
    }
    Ok(())
}

fn transcode_jpeg_to_jxl(src: &Path, dst: &Path, keep_exif: bool) -> Result<(), String> {
    let mut command = Command::new("cjxl");
    command.arg("--container=1");
    if !keep_exif {
        for metadata in ["strip=exif", "strip=xmp", "strip=jumbf"] {
            command.arg("-x").arg(metadata);
        }
        command.arg("--allow_jpeg_reconstruction=0");
    }
    let output = command
        .arg(src)
        .arg(dst)
        .output()
        .map_err(|e| format!("cjxl spawn: {e}"))?;
    if !output.status.success() {
        return Err(command_failure("cjxl", output.status, &output.stderr));
    }
    Ok(())
}

fn ppm_bytes(img: &DynamicImage) -> Vec<u8> {
    let rgb = img.to_rgb8();
    let header = format!("P6\n{} {}\n255\n", rgb.width(), rgb.height());
    let mut ppm = Vec::with_capacity(header.len() + rgb.as_raw().len());
    ppm.extend_from_slice(header.as_bytes());
    ppm.extend_from_slice(rgb.as_raw());
    ppm
}

fn png_bytes(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    let encoder = PngEncoder::new_with_quality(
        &mut png,
        CompressionType::Uncompressed,
        PngFilterType::NoFilter,
    );
    if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        encoder
            .write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|e| format!("png encode: {e}"))?;
    } else {
        let rgb = img.to_rgb8();
        encoder
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("png encode: {e}"))?;
    }
    Ok(png)
}

fn run_with_stdin(mut command: Command, input: &[u8], name: &str) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{name} spawn: {e}"))?;

    child
        .stdin
        .as_mut()
        .ok_or_else(|| format!("{name} stdin unavailable"))?
        .write_all(input)
        .map_err(|e| format!("{name} stdin write: {e}"))?;
    drop(child.stdin.take());

    let output = child
        .wait_with_output()
        .map_err(|e| format!("{name} wait: {e}"))?;
    if !output.status.success() {
        return Err(command_failure(name, output.status, &output.stderr));
    }
    Ok(())
}

fn encode_jpeg(img: &DynamicImage, dst: &Path, quality: f32) -> Result<(), String> {
    let mut command = Command::new("cjpeg");
    command
        .arg("-quality")
        .arg(format!("{}", quality.round() as i32))
        .arg("-outfile")
        .arg(dst);
    run_with_stdin(command, &ppm_bytes(img), "cjpeg")
}

fn encode_avif(img: &DynamicImage, dst: &Path, quality: f32) -> Result<(), String> {
    let png = png_bytes(img)?;
    let mut command = Command::new("avifenc");
    command
        .arg("--qcolor")
        .arg(format!("{}", quality.round() as i32))
        .arg("--stdin")
        .arg("--input-format")
        .arg("png")
        .arg(dst);
    run_with_stdin(command, &png, "avifenc")
}

fn encode_jxl(img: &DynamicImage, dst: &Path, quality: f32) -> Result<(), String> {
    let mut command = Command::new("cjxl");
    command
        .arg("-q")
        .arg(format!("{}", quality.round() as i32))
        .arg("-e")
        .arg("7")
        .arg("--container=1")
        .arg("-")
        .arg(dst);
    run_with_stdin(command, &ppm_bytes(img), "cjxl")
}

fn encode_heic(img: &DynamicImage, dst: &Path, quality: f32) -> Result<(), String> {
    let tmp = TmpFile::new("tif");
    img.save(tmp.path())
        .map_err(|e| format!("tif write: {e}"))?;

    let output = Command::new("heif-enc")
        .arg("-q")
        .arg(format!("{}", quality.round() as i32))
        .arg(tmp.path())
        .arg("-o")
        .arg(dst)
        .output()
        .map_err(|e| format!("heif-enc spawn: {e}"))?;

    if !output.status.success() {
        return Err(command_failure("heif-enc", output.status, &output.stderr));
    }
    Ok(())
}

fn command_failure(name: &str, status: std::process::ExitStatus, stderr: &[u8]) -> String {
    let detail = String::from_utf8_lossy(stderr);
    let detail = detail.trim();
    if detail.is_empty() {
        format!("{name} exited with {status}")
    } else {
        format!("{name} exited with {status}: {}", truncate_stderr(detail))
    }
}

fn truncate_stderr(stderr: &str) -> &str {
    const LIMIT: usize = 1200;
    let mut end = stderr.len().min(LIMIT);
    while !stderr.is_char_boundary(end) {
        end -= 1;
    }
    &stderr[..end]
}

struct TmpFile {
    path: PathBuf,
}

impl TmpFile {
    fn new(ext: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "img_convert_{}_{}.{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed),
            ext
        );
        Self {
            path: temp_root().join(name),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TmpFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn temp_root() -> PathBuf {
    let shm = PathBuf::from("/dev/shm");
    if shm.is_dir() {
        shm
    } else {
        std::env::temp_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_targets_short_side() {
        let img = DynamicImage::new_rgb8(4000, 3000);
        let resized = resize(img, Some(1440));
        assert_eq!(resized.width().min(resized.height()), 1440);
        let ratio = resized.width() as f64 / resized.height() as f64;
        assert!((ratio - 4.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn resize_noop_when_already_small() {
        let img = DynamicImage::new_rgb8(800, 600);
        let resized = resize(img, Some(3000));
        assert_eq!(resized.width(), 800);
        assert_eq!(resized.height(), 600);
    }

    #[test]
    fn resize_handles_portrait() {
        let img = DynamicImage::new_rgb8(3000, 4000);
        let resized = resize(img, Some(1440));
        assert_eq!(resized.width(), 1440);
        assert_eq!(resized.height(), 1920);
    }

    #[test]
    fn resize_original_is_noop() {
        let img = DynamicImage::new_rgb8(3000, 4000);
        let resized = resize(img, None);
        assert_eq!(resized.width(), 3000);
        assert_eq!(resized.height(), 4000);
    }

    #[test]
    fn png_bytes_preserves_alpha() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 0, 0, 128]),
        ));
        let png = png_bytes(&img).unwrap();
        let decoded = image::load_from_memory(&png).unwrap();
        assert!(decoded.color().has_alpha());
    }

    #[test]
    fn png_bytes_rgb_has_no_alpha() {
        let img =
            DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([255, 0, 0])));
        let png = png_bytes(&img).unwrap();
        let decoded = image::load_from_memory(&png).unwrap();
        assert!(!decoded.color().has_alpha());
    }

    #[test]
    fn truncate_stderr_preserves_utf8_boundaries() {
        let stderr = "a".repeat(1199) + "€more";
        let truncated = truncate_stderr(&stderr);
        assert!(truncated.len() <= 1200);
        assert!(truncated.is_char_boundary(truncated.len()));
    }

    /// Landscape JPEG whose EXIF says "rotate 90 degrees clockwise".
    fn write_rotated_jpeg(path: &Path) {
        let exif = [
            b"II*\0".as_slice(),
            &8u32.to_le_bytes(),
            &1u16.to_le_bytes(),
            &0x0112u16.to_le_bytes(),
            &3u16.to_le_bytes(),
            &1u32.to_le_bytes(),
            &6u32.to_le_bytes(),
            &0u32.to_le_bytes(),
        ]
        .concat();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(fs::File::create(path).unwrap());
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .encode_image(&DynamicImage::new_rgb8(64, 48))
            .unwrap();
    }

    #[test]
    fn open_image_applies_exif_orientation() {
        let src = TmpFile::new("jpg");
        write_rotated_jpeg(src.path());
        let img = open_image(src.path()).unwrap();
        assert_eq!((img.width(), img.height()), (48, 64));
    }

    #[test]
    fn jpeg_to_jxl_without_exif_succeeds() {
        if !command_available("cjxl") {
            return;
        }
        let src = TmpFile::new("jpg");
        let dst = TmpFile::new("jxl");
        write_rotated_jpeg(src.path());
        transcode_jpeg_to_jxl(src.path(), dst.path(), false).unwrap();
        assert!(dst.path().metadata().unwrap().len() > 0);
    }
}
