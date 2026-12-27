//! The menu icons, decoded from the original `.ico` files into the
//! premultiplied pixels a menu bitmap takes.

/// An icon of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The "File Converter" item.
    Application,
    Folder,
    /// Shown only when `DisplayPresetIcons` asks for it.
    Preset,
    /// "Configure presets...".
    Settings,
}

impl Icon {
    pub const ALL: [Self; 4] = [
        Self::Application,
        Self::Folder,
        Self::Preset,
        Self::Settings,
    ];

    /// The `.ico` file, a copy of the original resource.
    pub const fn file(self) -> &'static [u8] {
        match self {
            Self::Application => include_bytes!("../resources/ApplicationIcon.ico"),
            Self::Folder => include_bytes!("../resources/FolderIcon.ico"),
            Self::Preset => include_bytes!("../resources/PresetIcon.ico"),
            Self::Settings => include_bytes!("../resources/SettingsIcon.ico"),
        }
    }
}

/// Pixels from the top row down, `0xAARRGGBB` with colour premultiplied by
/// alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG";
const HEADER_SIZE: usize = 6;
const ENTRY_SIZE: usize = 16;

/// Decodes the image of `ico` whose size is closest to `wanted` pixels, at its
/// own size, as `new Icon(icon, size)` picks it. Of two equally close ones the
/// one with more colours wins, then the first.
///
/// PNG images are passed over: only the 256 pixel ones of these files are, and
/// a menu icon is far smaller. `None` when `ico` holds nothing else or is
/// malformed.
pub fn decode(ico: &[u8], wanted: u32) -> Option<Image> {
    let count = usize::from(u16_at(ico, 4)?);
    let best = (0..count)
        .filter_map(|index| {
            let entry = ico
                .get(HEADER_SIZE + index * ENTRY_SIZE..)?
                .get(..ENTRY_SIZE)?;
            let side = |byte: u8| if byte == 0 { 256 } else { u32::from(byte) };
            let distance = side(entry[0]).abs_diff(wanted) + side(entry[1]).abs_diff(wanted);
            let depth = match entry[2] {
                0 => u16_at(entry, 6)?,
                1..16 => 1,
                _ => 4,
            };
            let length = usize::try_from(u32_at(entry, 8)?).ok()?;
            let offset = usize::try_from(u32_at(entry, 12)?).ok()?;
            let data = ico.get(offset..)?.get(..length)?;
            (!data.starts_with(PNG_SIGNATURE))
                .then_some(((distance, u16::MAX - depth, index), data))
        })
        .min_by_key(|&(key, _)| key)?;
    decode_bitmap(best.1)
}

/// The DIB of an icon: header, palette, colour rows, then a 1 bit
/// transparency mask, both bottom up.
fn decode_bitmap(data: &[u8]) -> Option<Image> {
    let header = usize::try_from(u32_at(data, 0)?).ok()?;
    let width = u32_at(data, 4)?;
    // The height counts the colour rows and the mask rows.
    let height = u32_at(data, 8)? / 2;
    let bits = u16_at(data, 14)?;
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) || !matches!(bits, 4 | 32) {
        return None;
    }
    let (w, h) = (width as usize, height as usize);

    let colours = match (bits, u32_at(data, 32)?) {
        (32, _) => 0,
        (_, 0) => 1 << bits,
        (_, used) => usize::try_from(used).ok()?.min(256),
    };
    let palette = data.get(header..)?.get(..colours * 4)?;
    let stride = (w * usize::from(bits)).div_ceil(32) * 4;
    let mask_stride = w.div_ceil(32) * 4;
    let rows = data.get(header + palette.len()..)?;
    let (rows, mask) = rows.split_at_checked(stride * h)?;
    let mask = mask.get(..mask_stride * h)?;

    let mut pixels = Vec::with_capacity(w * h);
    let mut masked = Vec::with_capacity(w * h);
    for (row, mask_row) in rows
        .chunks_exact(stride)
        .zip(mask.chunks_exact(mask_stride))
        .rev()
    {
        for x in 0..w {
            masked.push(mask_row[x / 8] & (0x80 >> (x % 8)) != 0);
            pixels.push(if bits == 32 {
                u32_at(row, x * 4)?
            } else {
                let byte = row[x / 2];
                let index = if x % 2 == 0 { byte >> 4 } else { byte & 0x0F };
                u32_at(palette, usize::from(index) * 4)? & 0x00FF_FFFF
            });
        }
    }

    // Without an alpha channel the mask decides what is visible.
    if pixels.iter().all(|pixel| pixel >> 24 == 0) {
        for (pixel, masked) in pixels.iter_mut().zip(masked) {
            *pixel = if masked { 0 } else { *pixel | 0xFF00_0000 };
        }
    }
    for pixel in &mut pixels {
        *pixel = premultiply(*pixel);
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}

fn premultiply(pixel: u32) -> u32 {
    let [blue, green, red, alpha] = pixel.to_le_bytes();
    // Rounded, so that 0 and 255 alpha are exact.
    let scale = |colour: u8| ((u32::from(colour) * u32::from(alpha) + 127) / 255) as u8;
    u32::from_le_bytes([scale(blue), scale(green), scale(red), alpha])
}

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_of_the_original_resources() {
        let originals = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Application/FileConverterExtension/Resources");
        // Gone once the original implementation is removed.
        if !originals.is_dir() {
            return;
        }
        for (icon, name) in Icon::ALL.into_iter().zip([
            "ApplicationIcon.ico",
            "FolderIcon.ico",
            "PresetIcon.ico",
            "SettingsIcon.ico",
        ]) {
            assert_eq!(
                std::fs::read(originals.join(name)).expect("original"),
                icon.file(),
                "{name}"
            );
        }
    }

    #[test]
    fn every_icon_decodes_at_every_menu_size() {
        for icon in Icon::ALL {
            for wanted in [16, 20, 24, 32, 40, 48, 64] {
                let image = decode(icon.file(), wanted).expect("image");
                assert_eq!(
                    image.pixels.len(),
                    (image.width * image.height) as usize,
                    "{icon:?} {wanted}"
                );
                assert!(image.pixels.iter().any(|p| p >> 24 == 0xFF), "{icon:?}");
                assert!(image.pixels.iter().any(|p| p >> 24 == 0), "{icon:?}");
                for pixel in &image.pixels {
                    let [blue, green, red, alpha] = pixel.to_le_bytes();
                    assert!(blue.max(green).max(red) <= alpha, "not premultiplied");
                }
            }
        }
    }

    #[test]
    fn closest_size_without_scaling() {
        let side = |icon: Icon, wanted| decode(icon.file(), wanted).expect("image").width;
        for (wanted, expected) in [(16, 16), (20, 16), (24, 24), (32, 32), (40, 32), (48, 48)] {
            assert_eq!(side(Icon::Application, wanted), expected, "{wanted}");
        }
        assert_eq!(side(Icon::Preset, 64), 48);
    }

    #[test]
    fn premultiplies() {
        assert_eq!(premultiply(0x8040_80FF), 0x8020_4080);
        assert_eq!(premultiply(0x00FF_FFFF), 0);
        assert_eq!(premultiply(0xFF12_3456), 0xFF12_3456);
    }

    #[test]
    fn damaged_files_are_refused_without_panicking() {
        let file = Icon::Preset.file();
        for length in (0..file.len()).step_by(7) {
            let _ = decode(&file[..length], 16);
        }
        for position in 0..file.len().min(400) {
            let mut damaged = file.to_vec();
            damaged[position] = 0xFF;
            let _ = decode(&damaged, 16);
        }
        assert_eq!(decode(&[], 16), None);
    }
}
