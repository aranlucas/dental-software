//! Display copies only. Preserve the original sample values in the linked Part 10 file.
use super::*;
use reader::File;
#[derive(Clone, Copy)]
pub(super) struct Window {
    pub(super) center: f64,
    pub(super) width: f64,
}
pub(super) struct Image<'a> {
    data: &'a [u8],
    pub(super) rows: usize,
    pub(super) cols: usize,
    pub(super) allocated: u16,
    pub(super) stored: u16,
    pub(super) negative: bool,
    pub(super) windows: Vec<Window>,
}

fn numbers(file: &File<'_>, tag: u32) -> ApiResult<Vec<f64>> {
    if !file.has(tag) {
        return Ok(vec![]);
    }
    let mut values = Vec::new();
    for s in file.string(tag, b"DS")?.split('\\') {
        let v = s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() <= 1_000_000.)
            .ok_or_else(|| bad("Use finite DICOM window or rescale values."))?;
        if values.len() >= 16 || s.len() > 16 {
            return Err(bad("Too many or oversized DICOM decimal values."));
        }
        values.push(v);
    }
    Ok(values)
}
fn windows(file: &File<'_>) -> ApiResult<Vec<Window>> {
    let centers = numbers(file, 0x00281050)?;
    let widths = numbers(file, 0x00281051)?;
    if centers.len() != widths.len() || widths.iter().any(|&w| w < 1.) {
        return Err(bad(
            "Check paired DICOM window centers and widths. Width must be at least one.",
        ));
    }
    Ok(centers
        .into_iter()
        .zip(widths)
        .map(|(center, width)| Window { center, width })
        .collect())
}

impl Window {
    // PS3.3 C.11.2.1.2.1, LINEAR. A width of one is a threshold.
    fn value(self, x: f64) -> u8 {
        let at = self.center - 0.5;
        let half = (self.width - 1.0) * 0.5;
        if x <= at - half {
            0
        } else if x > at + half {
            255
        } else {
            (((x - at) / (self.width - 1.0) + 0.5) * 255.0).round() as u8
        }
    }
}

impl<'a> Image<'a> {
    pub(super) fn read(file: &File<'a>) -> ApiResult<Self> {
        if file.short(0x00280002)? != 1
            || file.has(0x00280008) && file.string(0x00280008, b"IS")?.parse::<i32>() != Ok(1)
        {
            return Err(bad(
                "Only single-frame grayscale dental images are supported.",
            ));
        }
        let negative = match file.string(0x00280004, b"CS")? {
            "MONOCHROME1" => true,
            "MONOCHROME2" => false,
            _ => return Err(bad("Use MONOCHROME1 or MONOCHROME2 pixel data.")),
        };
        let lut = file.optional(0x20500020, b"CS")?;
        if !lut.is_empty() && lut != if negative { "INVERSE" } else { "IDENTITY" } {
            return Err(bad(
                "Conflicting DICOM grayscale polarity and presentation LUT.",
            ));
        }
        if [
            0x00283000, 0x00283010, 0x20500010, 0x00181600, 0x7fe00008, 0x7fe00009,
        ]
        .iter()
        .any(|&t| file.has(t))
            || !matches!(file.optional(0x00281056, b"CS")?, "" | "LINEAR")
            || !matches!(numbers(file, 0x00281052)?.as_slice(), [] | [0.0])
            || !matches!(numbers(file, 0x00281053)?.as_slice(), [] | [1.0])
        {
            return Err(bad(
                "Custom LUTs, shutters, nonlinear windows and rescaled samples are unsupported.",
            ));
        }
        let allocated = file.short(0x00280100)?;
        let stored = file.short(0x00280101)?;
        if !matches!(allocated, 8 | 16)
            || !(8..=allocated).contains(&stored)
            || file.short(0x00280102)? != stored - 1
            || file.short(0x00280103)? != 0
        {
            return Err(bad(
                "Use unsigned 8–16 bit samples in native 8 or 16 bit words.",
            ));
        }
        let rows = usize::from(file.short(0x00280010)?);
        let cols = usize::from(file.short(0x00280011)?);
        if !(1..=8192).contains(&rows) || !(1..=8192).contains(&cols) || rows * cols > 4_800_000 {
            return Err(bad(
                "Use up to 4.8 million pixels and 8192 pixels on either side.",
            ));
        }
        let n = rows * cols * usize::from(allocated / 8);
        let data = file.pixels(allocated)?;
        if data.len() != n.next_multiple_of(2) {
            return Err(bad("Pixel data does not match the image dimensions."));
        }
        Ok(Self {
            data: &data[..n],
            rows,
            cols,
            allocated,
            stored,
            negative,
            windows: windows(file)?,
        })
    }
    pub(super) fn default_window(&self) -> Window {
        let width = f64::from(1u32 << self.stored);
        self.windows.first().copied().unwrap_or(Window {
            center: width / 2.0,
            width,
        })
    }
    fn sample(&self, i: usize) -> u16 {
        if self.allocated == 8 {
            u16::from(self.data[i])
        } else {
            let raw = u16::from_le_bytes([self.data[2 * i], self.data[2 * i + 1]]);
            raw & (u16::MAX >> (16 - self.stored))
        }
    }
    /// Copy only used pixel bits. Exclude file metadata and odd-byte padding.
    pub(super) fn packed(&self) -> Vec<u8> {
        if self.allocated == 8 {
            return self.data.to_vec();
        }
        (0..self.rows * self.cols)
            .flat_map(|i| self.sample(i).to_le_bytes())
            .collect()
    }
    pub(super) fn png(&self, window: Window, max_side: usize) -> ApiResult<Vec<u8>> {
        let step = self.rows.max(self.cols).div_ceil(max_side).max(1);
        let (w, h) = (self.cols.div_ceil(step), self.rows.div_ceil(step));
        let mut out = Vec::with_capacity(w * h);
        for y in (0..self.rows).step_by(step) {
            for x in (0..self.cols).step_by(step) {
                let intensity = window.value(f64::from(self.sample(y * self.cols + x)));
                out.push(if self.negative {
                    255 - intensity
                } else {
                    intensity
                })
            }
        }
        let mut bytes = vec![];
        let fail = |_| bad("Could not render a grayscale PNG from this file.");
        {
            let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header().map_err(fail)?;
            writer.write_image_data(&out).map_err(fail)?;
            writer.finish().map_err(fail)?;
        }
        if bytes.len() > MAX {
            return Err(bad("Display copy exceeds 5 MiB."));
        }
        Ok(bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsigned_full_range_midpoint_and_threshold() {
        let full = Window {
            center: 128.,
            width: 256.,
        };
        for n in 0..=255u8 {
            assert_eq!(full.value(f64::from(n)), n)
        }
        let mid = Window {
            center: 101.,
            width: 11.,
        };
        assert_eq!(
            [95., 96., 100.5, 105., 106.].map(|v| mid.value(v)),
            [0, 13, 128, 242, 255]
        );
        let w = Window {
            center: 5.5,
            width: 1.,
        };
        assert_eq!([4., 5., 6.].map(|v| w.value(v)), [0, 0, 255])
    }
}
