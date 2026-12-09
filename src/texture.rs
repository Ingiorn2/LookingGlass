use crate::assets::Assets;
use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;

pub struct RgbaImage {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

pub fn decode_ftx(b: &[u8]) -> Result<RgbaImage> {
    ensure!(b.len() >= 12, "Truncated FTX header");
    let w = u32::from_le_bytes(b[0..4].try_into()?);
    let h = u32::from_le_bytes(b[4..8].try_into()?);
    ensure!(
        w > 0 && h > 0 && w <= 4096 && h <= 4096,
        "Invalid or oversized FTX dimensions: {w}x{h}"
    );
    let bytes = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .context("FTX size overflow")?;
    ensure!(
        b.len() == 12 + bytes,
        "FTX payload size mismatch: {} versus {}",
        b.len(),
        12 + bytes
    );
    Ok(RgbaImage {
        width: w as u16,
        height: h as u16,
        pixels: b[12..].to_vec(),
    })
}

#[derive(Clone, Default, Debug)]
pub struct MaterialSpec {
    pub face_side: crate::materials::FaceSide,
    pub candidates: Vec<String>,
    pub hidden: bool,
    pub unlit: bool,
    pub transparent: bool,
    pub sky: bool,
    pub portal_sky: bool,
    pub camera_portal: bool,
    pub cloud_height: f32,
    pub deforms: Vec<crate::materials::Deform>,
    pub fog: Option<[f32; 4]>,
    pub stages: Vec<crate::materials::Stage>,
}

pub type Materials = std::sync::Arc<BTreeMap<String, MaterialSpec>>;

pub fn read_materials(assets: &mut Assets) -> Result<Materials> {
    let _stage = crate::frame_profile::load_stage("material_definitions");
    if let Some(materials) = &assets.materials {
        return Ok(materials.clone());
    }
    let files = assets
        .names()
        .filter(|n| n.ends_with(".shader"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut result = BTreeMap::new();
    for name in files {
        let bytes = assets.read(&name)?;
        let text = String::from_utf8_lossy(&bytes);
        result.extend(
            crate::materials::parse(&text).with_context(|| format!("Material file {name}"))?,
        );
    }
    let materials = Materials::new(result);
    assets.materials = Some(materials.clone());
    Ok(materials)
}

pub fn resolve(
    assets: &Assets,
    name: &str,
    specs: &BTreeMap<String, MaterialSpec>,
) -> Option<String> {
    let key = name.trim_start_matches('/').to_ascii_lowercase();
    let candidates = specs
        .get(&key)
        // Model declarations often name a shader using its image extension.
        .or_else(|| key.rsplit_once('.').and_then(|(stem, _)| specs.get(stem)))
        .map(|s| s.candidates.as_slice())
        .unwrap_or(&[]);
    for candidate in candidates
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(key.as_str()))
    {
        let candidate = candidate.trim_start_matches('/');
        let stem = candidate
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(candidate);
        for ext in ["ftx", "tga", "jpg", "png"] {
            let path = format!("{stem}.{ext}");
            if assets.contains(&path) {
                return Some(path);
            }
        }
    }
    None
}

pub fn decode(assets: &mut Assets, name: &str) -> Result<RgbaImage> {
    let image = decode_full(assets, name)?;
    if scalable(name) {
        Ok(shrink_to_fit(image, texture_max()))
    } else {
        Ok(image)
    }
}

/// Largest side kept for world and model textures; 0 keeps originals.
/// ARM Linux handhelds default to 512 so textures fit in 1 GB of shared RAM.
/// Override with LOOKING_GLASS_TEXTURE_MAX (for example 256, or 0 to disable).
fn texture_max() -> u32 {
    static MAX: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| {
        let default = if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            512
        } else {
            0
        };
        std::env::var("LOOKING_GLASS_TEXTURE_MAX")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    })
}

/// World, sky and model textures only: 2D art and font atlases keep their
/// pixel size because layout code reads it.
fn scalable(name: &str) -> bool {
    let name = name.replace('\\', "/").to_ascii_lowercase();
    ["textures/", "models/", "env/"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Halves the image with a 2x2 box filter until both sides fit within `max`.
pub fn shrink_to_fit(mut image: RgbaImage, max: u32) -> RgbaImage {
    if max == 0 {
        return image;
    }
    while (u32::from(image.width) > max || u32::from(image.height) > max)
        && (image.width > 1 || image.height > 1)
    {
        image = halve(&image);
    }
    image
}

fn halve(image: &RgbaImage) -> RgbaImage {
    let (w, h) = (usize::from(image.width), usize::from(image.height));
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut pixels = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let mut sum = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (2 * x + dx).min(w - 1);
                    let sy = (2 * y + dy).min(h - 1);
                    sum += u32::from(image.pixels[(sy * w + sx) * 4 + c]);
                }
                pixels[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    RgbaImage {
        width: nw as u16,
        height: nh as u16,
        pixels,
    }
}

fn decode_full(assets: &mut Assets, name: &str) -> Result<RgbaImage> {
    let bytes = assets.read(name)?;
    let _stage = crate::frame_profile::load_stage("texture_decode");
    if name.ends_with(".ftx") {
        return decode_ftx(&bytes).with_context(|| name.to_owned());
    }
    let format = if name.ends_with(".tga") {
        image::ImageFormat::Tga
    } else if name.ends_with(".jpg") {
        image::ImageFormat::Jpeg
    } else {
        image::ImageFormat::Png
    };
    let mut reader = image::io::Reader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?.to_rgba8();
    ensure!(image.width() > 0 && image.height() > 0, "Empty image");
    Ok(RgbaImage {
        width: image.width() as u16,
        height: image.height() as u16,
        pixels: image.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_cache_is_scoped_to_a_mount_and_honors_overrides() -> Result<()> {
        use std::{fs, io::Write, sync::Arc};
        let dir = std::env::temp_dir().join(format!("lg-materials-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let pack = |filename: &str, flag: &str| -> Result<()> {
            let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(filename))?);
            zip.start_file("scripts/test.shader", zip::write::FileOptions::default())?;
            writeln!(zip, "test/surface\n{{\nsurfaceparm {flag}\n}}")?;
            zip.finish()?;
            Ok(())
        };
        pack("pak0.pk3", "sky")?;
        let mut base = Assets::open(&dir)?;
        let old = read_materials(&mut base)?;
        assert!(old["test/surface"].sky);
        pack("pak1.pk3", "nodraw")?;
        let mut modified = Assets::open(&dir)?;
        let new = read_materials(&mut modified)?;
        assert!(new["test/surface"].hidden && !new["test/surface"].sky);
        assert!(Arc::ptr_eq(&old, &read_materials(&mut base)?));
        drop((base, modified));
        fs::remove_file(dir.join("pak0.pk3"))?;
        fs::remove_file(dir.join("pak1.pk3"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn ftx_preserves_rgba_and_rejects_bad_sizes() {
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[17, 23, 42, 255]);
        let image = decode_ftx(&b).unwrap();
        assert_eq!(image.pixels, [17, 23, 42, 255]);
        b.pop();
        assert!(decode_ftx(&b).is_err());
        b[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_ftx(&b).is_err());
        assert!(decode_ftx(&[]).is_err());
    }

    #[test]
    fn shrink_halves_until_it_fits_and_averages_pixels() {
        let image = RgbaImage {
            width: 4,
            height: 2,
            pixels: [[0, 0, 0, 255], [255, 255, 255, 255]]
                .iter()
                .cycle()
                .take(8)
                .flatten()
                .copied()
                .collect(),
        };
        let small = shrink_to_fit(image, 2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.pixels, [128, 128, 128, 255, 128, 128, 128, 255]);
        let odd = RgbaImage {
            width: 3,
            height: 1,
            pixels: vec![10; 12],
        };
        let odd = shrink_to_fit(odd, 1);
        assert_eq!((odd.width, odd.height), (1, 1));
        let kept = RgbaImage {
            width: 8,
            height: 8,
            pixels: vec![7; 256],
        };
        assert_eq!(shrink_to_fit(kept, 0).width, 8);
        assert!(scalable("Textures/Village/Wall.ftx") && !scalable("gfx/2d/fonts/a.tga"));
    }
}
