use anyhow::{Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
use rustix::io::Errno;
use serde_json::Value;
use std::{
    fs::File,
    io::{Cursor, Read},
    os::unix::fs::MetadataExt,
    path::Path,
};
use uuid::Uuid;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DIMENSION: u32 = 8192;
const MAX_PIXELS: u64 = 12_000_000;
const PREVIEW_SIZE: u32 = 480;
// Keep the upload within a portable 2D texture size even for very wide images.
const VIEWER_TEXTURE_SIZE: u32 = 4096;

#[derive(Clone, PartialEq, Eq)]
pub struct ImageRef {
    handle: String,
    // A live attachment supplies these. Older database rows keep just the handle.
    metadata: Option<(u64, ImageFormat)>,
}

impl ImageRef {
    pub(crate) fn handle(&self) -> &str {
        &self.handle
    }

    pub fn from_wire(value: &Value) -> Option<Self> {
        let mut image = Self::from_cache_handle(value["sgiCacheHandle"].as_str()?.into())?;
        let mime = value["contentType"].as_str()?;
        let format = if mime.eq_ignore_ascii_case("image/png") {
            ImageFormat::Png
        } else if mime.eq_ignore_ascii_case("image/jpeg") {
            ImageFormat::Jpeg
        } else {
            return None;
        };
        let size = value["size"]
            .as_u64()
            .filter(|&n| n > 0 && n <= MAX_BYTES)?;
        image.metadata = Some((size, format));
        Some(image)
    }

    pub(crate) fn from_cache_handle(handle: String) -> Option<Self> {
        valid_hex(handle.strip_prefix("v1-").unwrap_or(&handle)).then_some(Self {
            handle,
            metadata: None,
        })
    }
}

fn valid_hex(handle: &str) -> bool {
    handle.len() == 64
        && handle
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn private_directory(file: File) -> Result<File> {
    let meta = file.metadata()?;
    ensure!(
        meta.is_dir()
            && meta.uid() == rustix::process::geteuid().as_raw()
            && meta.mode() & 0o777 == 0o700,
        "Image cache directory is not private"
    );
    Ok(file)
}

fn open_cache(root: &Path, aci: &str) -> Result<File> {
    let account_dir = format!("received-images-{}", Uuid::parse_str(aci)?);
    let dir_flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut dir = private_directory(open(root, dir_flags, Mode::empty())?.into())?;
    for name in ["signal-cli", "data", account_dir.as_str()] {
        dir = private_directory(openat(&dir, name, dir_flags, Mode::empty())?.into())?;
    }
    Ok(dir)
}

/// Only immutable publication handles are eligible for asynchronous cleanup.
pub(crate) fn purge_image(root: &Path, aci: &str, handle: &str) -> Result<()> {
    ensure!(
        handle.strip_prefix("v1-").is_some_and(valid_hex),
        "Invalid image purge handle"
    );
    let dir = match open_cache(root, aci) {
        Ok(dir) => dir,
        Err(error) if error.downcast_ref::<Errno>() == Some(&Errno::NOENT) => return Ok(()),
        Err(error) => return Err(error),
    };
    match unlinkat(&dir, handle, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Read from the opted-in backend's cache, never from a path supplied by a message.
fn read_image(root: &Path, aci: &str, image: &ImageRef) -> Result<Vec<u8>> {
    let dir = open_cache(root, aci)?;
    // NONBLOCK prevents an unexpected FIFO from blocking the worker before inspection.
    let file = File::from(openat(
        &dir,
        image.handle.as_str(),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    let size = meta.len();
    ensure!(
        meta.is_file()
            && meta.uid() == rustix::process::geteuid().as_raw()
            && meta.nlink() == 1
            && meta.mode() & 0o777 == 0o600
            && (1..=MAX_BYTES).contains(&size)
            && image.metadata.is_none_or(|(expected, _)| expected == size),
        "Invalid cached image file"
    );
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == size, "Cached image size changed");
    Ok(bytes)
}

fn decode_image(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(
        width > 0
            && height > 0
            && u64::from(width) * u64::from(height) <= MAX_PIXELS
            && decoder.total_bytes() <= MAX_PIXELS * 8,
        "Image dimensions exceed preview limits"
    );
    Ok(DynamicImage::from_decoder(decoder)?)
}

pub fn load_preview(root: &Path, aci: &str, image: &ImageRef) -> Result<RgbaImage> {
    Ok(load_image(root, aci, image, PREVIEW_SIZE)
        .inspect_err(log_preview_failure)?
        .pixels)
}

pub struct ViewerPixels {
    pub pixels: RgbaImage,
    pub original_size: [u32; 2],
}

pub fn load_viewer_image(root: &Path, aci: &str, image: &ImageRef) -> Result<ViewerPixels> {
    load_image(root, aci, image, VIEWER_TEXTURE_SIZE).inspect_err(log_preview_failure)
}

fn load_image(root: &Path, aci: &str, image: &ImageRef, max_edge: u32) -> Result<ViewerPixels> {
    let bytes = read_image(root, aci, image)?;
    let format = match image.metadata {
        Some((_, format)) => format,
        None => image::guess_format(&bytes)?,
    };
    ensure!(
        matches!(format, ImageFormat::Png | ImageFormat::Jpeg),
        "Unsupported cached image"
    );
    let decoded = decode_image(&bytes, format)?;
    let original_size = [decoded.width(), decoded.height()];
    let pixels = if decoded.width().max(decoded.height()) > max_edge {
        decoded.thumbnail(max_edge, max_edge)
    } else {
        decoded
    };
    Ok(ViewerPixels {
        pixels: pixels.into_rgba8(),
        original_size,
    })
}

fn log_preview_failure(error: &anyhow::Error) {
    if error.downcast_ref::<Errno>() == Some(&Errno::NOENT) {
        eprintln!("Image preview unavailable: cache entry missing.");
    } else {
        eprintln!("Image preview unavailable: cache validation or decoding failed.");
    }
}
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

    pub const ACI: &str = "11111111-1111-4111-8111-111111111111";
    pub const HANDLE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    pub fn encode(format: ImageFormat, width: u32, height: u32) -> Result<Vec<u8>> {
        let mut data = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, height).write_to(&mut data, format)?;
        Ok(data.into_inner())
    }

    pub fn cache_dir(root: &Path, account: &str) -> Result<PathBuf> {
        let trusted = root.join("signal-cli");
        let data = trusted.join("data");
        let cache = data.join(format!("received-images-{account}"));
        fs::create_dir_all(&cache)?;
        for dir in [root, &trusted, &data, &cache] {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(cache)
    }

    pub fn write(cache: &Path, bytes: &[u8]) -> Result<PathBuf> {
        let file = cache.join(HANDLE);
        fs::write(&file, bytes)?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::{fixtures::*, *};
    use serde_json::json;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn saved_handle_uses_only_validated_cache_bytes() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path();
        let cache = cache_dir(root, ACI)?;
        assert!(ImageRef::from_cache_handle("../other".into()).is_none());
        let saved = ImageRef::from_cache_handle(HANDLE.into()).unwrap();
        assert!(load_preview(root, ACI, &saved).is_err());
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            write(&cache, &encode(format, 16, 24)?)?;
            assert_eq!(load_preview(root, ACI, &saved)?.dimensions(), (16, 24));
            assert_eq!(
                load_viewer_image(root, ACI, &saved)?.original_size,
                [16, 24]
            );
        }
        write(&cache, b"not an image")?;
        assert!(load_preview(root, ACI, &saved).is_err());
        Ok(())
    }

    #[test]
    fn preview_reads_only_a_private_file_in_the_requested_account_cache() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path();
        let cache = cache_dir(root, ACI)?;
        let png = encode(ImageFormat::Png, 960, 480)?;
        let image = ImageRef::from_wire(
            &json!({"sgiCacheHandle":HANDLE,"size":png.len(),"contentType":"image/png"}),
        )
        .unwrap();
        assert!(load_preview(root, ACI, &image).is_err()); // missing
        assert!(load_viewer_image(root, ACI, &image).is_err());
        let file = write(&cache, &png)?;
        assert_eq!(load_preview(root, ACI, &image)?.dimensions(), (480, 240));
        assert_eq!(
            load_viewer_image(root, ACI, &image)?.original_size,
            [960, 480]
        );
        assert!(load_preview(root, "22222222-2222-4222-8222-222222222222", &image).is_err());
        assert!(load_preview(root, "../wrong", &image).is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644))?;
        assert!(load_preview(root, ACI, &image).is_err());
        assert!(load_viewer_image(root, ACI, &image).is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
        let target = root.join("original");
        fs::hard_link(&file, &target)?;
        assert!(load_preview(root, ACI, &image).is_err());
        fs::remove_file(&file)?;
        symlink(&target, &file)?;
        assert!(load_preview(root, ACI, &image).is_err());
        let moved = root.join("moved");
        fs::rename(&cache, &moved)?;
        symlink(&moved, &cache)?;
        assert!(load_preview(root, ACI, &image).is_err());
        Ok(())
    }

    #[test]
    fn viewer_downsamples_images_wider_than_its_texture_limit() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path();
        let cache = cache_dir(root, ACI)?;
        let png = encode(ImageFormat::Png, VIEWER_TEXTURE_SIZE + 1, 2)?;
        write(&cache, &png)?;
        let image = ImageRef {
            handle: HANDLE.into(),
            metadata: Some((png.len() as u64, ImageFormat::Png)),
        };
        let viewer = load_viewer_image(root, ACI, &image)?;
        assert_eq!(viewer.pixels.width(), VIEWER_TEXTURE_SIZE);
        assert_eq!(viewer.original_size, [VIEWER_TEXTURE_SIZE + 1, 2]);
        Ok(())
    }

    #[test]
    fn rejects_malformed_handles_metadata_and_payloads() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let cache = cache_dir(scratch.path(), ACI)?;
        for invalid in [
            json!({"sgiCacheHandle":"../ignored","size":16,"contentType":"image/png"}),
            json!({"sgiCacheHandle":HANDLE,"size":MAX_BYTES + 1,"contentType":"image/png"}),
            json!({"sgiCacheHandle":HANDLE,"size":16,"contentType":"image/gif"}),
        ] {
            assert!(ImageRef::from_wire(&invalid).is_none());
        }
        let jpeg = encode(ImageFormat::Jpeg, 8, 12)?;
        let wide = encode(ImageFormat::Png, MAX_DIMENSION + 1, 1)?;
        let many_pixels = encode(ImageFormat::Png, 4000, 3001)?;
        assert!(decode_image(&wide, ImageFormat::Png).is_err());
        assert!(decode_image(&many_pixels, ImageFormat::Png).is_err());
        let mut image = ImageRef {
            handle: HANDLE.into(),
            metadata: Some((jpeg.len() as u64, ImageFormat::Jpeg)),
        };
        write(&cache, &jpeg)?;
        assert_eq!(
            load_preview(scratch.path(), ACI, &image)?.dimensions(),
            (8, 12)
        );
        image.metadata = Some((jpeg.len() as u64, ImageFormat::Png));
        assert!(load_preview(scratch.path(), ACI, &image).is_err());
        image.metadata = Some((jpeg.len() as u64, ImageFormat::Jpeg));
        write(&cache, &jpeg[..jpeg.len() / 2])?;
        assert!(load_preview(scratch.path(), ACI, &image).is_err()); // file size mismatch
        image.metadata = Some(((jpeg.len() / 2) as u64, ImageFormat::Jpeg));
        assert!(load_preview(scratch.path(), ACI, &image).is_err()); // truncated JPEG
        Ok(())
    }
}
