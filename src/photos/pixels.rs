//! Accept only the fixed RGB crop. No image headers, EXIF or video from a
//! chosen file enter the photo store. Both sizes are encoded by the server.
use super::*;
const WIDTH: usize = 256;
const REDUCTION: usize = 4;
pub(super) const BYTES: usize = WIDTH * WIDTH * 3;
pub(super) fn decode(v: &Value) -> ApiResult<Vec<u8>> {
    let error = || bad("Select a picture and review the square crop.");
    let encoded = v["pixels"]
        .as_str()
        .filter(|s| s.len() == BYTES / 3 * 4)
        .ok_or_else(error)?;
    let image = STANDARD.decode(encoded).map_err(|_| error())?;
    if image.len() != BYTES {
        return Err(error());
    }
    Ok(image)
}
fn thumbnail(rgb: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(BYTES / (REDUCTION * REDUCTION));
    let total = (REDUCTION * REDUCTION) as u32;
    for y in (0..WIDTH).step_by(REDUCTION) {
        for x in (0..WIDTH).step_by(REDUCTION) {
            let mut sum = [0_u32; 3];
            for dy in 0..REDUCTION {
                let start = ((y + dy) * WIDTH + x) * 3;
                for part in rgb[start..start + REDUCTION * 3].as_chunks::<3>().0 {
                    for (s, b) in sum.iter_mut().zip(part) {
                        *s += u32::from(*b)
                    }
                }
            }
            result.extend(sum.map(|s| ((s + total / 2) / total) as u8));
        }
    }
    result
}
pub(super) fn png(image: &[u8], small: bool) -> ApiResult<Vec<u8>> {
    let failure = |_| bad("Could not prepare a patient picture.");
    if image.len() != BYTES {
        return Err(bad("Check the patient picture dimensions."));
    }
    let side = if small { WIDTH / REDUCTION } else { WIDTH } as u32;
    let reduced = small.then(|| thumbnail(image));
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(failure)?;
    writer
        .write_image_data(reduced.as_deref().unwrap_or(image))
        .map_err(failure)?;
    writer.finish().map_err(failure)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn photos_thumbnails_average_colors_within_each_square() {
        let mut image = vec![0_u8; BYTES];
        for y in 0..4 {
            for x in 0..4 {
                let i = (y * WIDTH + x) * 3;
                image[i] = 255;
                image[i + 1] = (x * 40) as u8;
                image[i + 2] = (y * 60) as u8;
            }
        }
        let pixels = thumbnail(&image);
        assert_eq!(&pixels[..6], &[255, 60, 90, 0, 0, 0]);
        assert_eq!(pixels.len(), 64 * 64 * 3);
        assert!(png(&image[..BYTES - 1], true).is_err());
    }
}
