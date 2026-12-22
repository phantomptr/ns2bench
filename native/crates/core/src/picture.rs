//! Comparing pictures of the screen: a small copy (256x144) says whether two screens look the same.
//! Used by the test step `expect_picture` and by the comparison of two test results.

use anyhow::{anyhow, ensure, Result};
use base64::Engine as _;
use image::RgbImage;

pub const W: u32 = 256;
pub const H: u32 = 144;
/// How different the most different part (one of 16x9) may be, of 255, unless a step says otherwise.
/// The same screen captured twice differs by 1 to 3.
pub const TOLERANCE: f64 = 12.0;
const PREFIX: &str = "data:image/jpeg;base64,";

/// The small copy of a JPEG (every pixel the average of what it covers).
pub fn small(jpeg: &[u8]) -> Result<RgbImage> {
    let im = image::load_from_memory(jpeg)?.to_rgb8();
    let (sw, sh) = (im.width() as usize, im.height() as usize);
    ensure!(sw >= 16 && sh >= 16, "the picture is too small");
    let mut sums = vec![[0u32; 4]; (W * H) as usize];
    let columns: Vec<usize> = (0..sw).map(|x| x * W as usize / sw).collect();
    for (y, row) in im.as_raw().chunks_exact(sw * 3).enumerate() {
        let base = y * H as usize / sh * W as usize;
        for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
            let s = &mut sums[base + columns[x]];
            for i in 0..3 { s[i] += p[i] as u32; }
            s[3] += 1;
        }
    }
    // (a picture smaller than the copy leaves holes: those take the pixel they stand for)
    Ok(RgbImage::from_fn(W, H, |x, y| {
        let s = sums[(y * W + x) as usize];
        if s[3] == 0 { return *im.get_pixel(x * sw as u32 / W, y * sh as u32 / H); }
        image::Rgb([0, 1, 2].map(|i| (s[i] / s[3]) as u8))
    }))
}

/// The small copy as text, to keep inside a test.
pub fn to_text(jpeg: &[u8]) -> Result<String> {
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&small(jpeg)?)?;
    Ok(format!("{PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

/// The JPEG inside such a text.
pub fn jpeg_of(text: &str) -> Result<Vec<u8>> {
    let data = text.strip_prefix(PREFIX).ok_or_else(|| anyhow!("expect_picture must be a picture ({PREFIX}…): take it on the Tests & clips screen"))?;
    ensure!(data.len() < 2_000_000, "the picture in expect_picture is too large");
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| anyhow!("the picture in expect_picture is damaged"))
}

/// The strongest difference (0 to 255) in any of 16x9 parts of the picture, or of `region` of it.
pub fn difference(a: &RgbImage, b: &RgbImage, region: Option<[f64; 4]>) -> f64 {
    let r = region.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let at = |v: f64, n: u32| (v.clamp(0.0, 1.0) * n as f64).round() as u32;
    let (x0, y0) = (at(r[0], W).min(W - 1), at(r[1], H).min(H - 1));
    let (x1, y1) = (at(r[0] + r[2], W).clamp(x0 + 1, W), at(r[1] + r[3], H).clamp(y0 + 1, H));
    const C: u32 = 16;
    let mut most = 0.0f64;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let (mut sum, mut n) = ([0u32; 3], 0u32);
            for yy in y..(y + C).min(y1) { for xx in x..(x + C).min(x1) {
                let (p, q) = (a.get_pixel(xx, yy), b.get_pixel(xx, yy));
                for i in 0..3 { sum[i] += p[i].abs_diff(q[i]) as u32; }
                n += 1;
            } }
            // (one colour channel is enough: red and green buttons can be equally bright)
            most = most.max(sum.into_iter().max().unwrap_or(0) as f64 / n.max(1) as f64);
            x += C;
        }
        y += C;
    }
    (most * 10.0).round() / 10.0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// A screen of one colour with a box of another in it.
    pub fn screen(w: u32, h: u32, back: [u8; 3], at: (f64, f64), front: [u8; 3]) -> Vec<u8> {
        let im = RgbImage::from_fn(w, h, |x, y| {
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            image::Rgb(if (at.0..at.0 + 0.1).contains(&fx) && (at.1..at.1 + 0.15).contains(&fy) { front } else { back })
        });
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&im).unwrap();
        out
    }

    #[test]
    fn the_same_screen_matches_and_another_does_not() {
        let grey = [45, 45, 48];
        let one = screen(1920, 1080, grey, (0.2, 0.2), [230, 0, 18]);
        let text = to_text(&one).unwrap();
        assert!(text.len() < 20_000, "{}", text.len());
        let want = small(&jpeg_of(&text).unwrap()).unwrap();
        let diff = |j: &[u8], r| difference(&want, &small(j).unwrap(), r);
        // the same screen, from a card with another resolution
        assert!(diff(&screen(1280, 720, grey, (0.2, 0.2), [230, 0, 18]), None) < 8.0);
        // something moved, or has another colour of the same brightness
        let moved = screen(1920, 1080, grey, (0.6, 0.6), [230, 0, 18]);
        assert!(diff(&moved, None) > 40.0);
        assert!(diff(&screen(1920, 1080, grey, (0.2, 0.2), [0, 117, 18]), None) > 40.0);
        // only the part that is looked at counts
        assert!(diff(&moved, Some([0.0, 0.7, 0.5, 0.3])) < 5.0);
        assert!(jpeg_of("hello").is_err() && jpeg_of("data:image/jpeg;base64,!!").is_err());
    }
}
