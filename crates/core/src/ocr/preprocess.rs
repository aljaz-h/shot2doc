use image::RgbImage;

/// Inverts an RGB image (`255 - channel`) for dark-mode OCR without mutating the source.
pub fn invert_rgb(img: &RgbImage) -> RgbImage {
    let mut out = img.clone();
    for p in out.as_mut() {
        *p = 255u8.saturating_sub(*p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn invert_rgb_flips_all_channels() {
        let mut img = RgbImage::new(2, 1);
        img.put_pixel(0, 0, Rgb([0, 127, 255]));
        img.put_pixel(1, 0, Rgb([10, 20, 30]));
        let inv = invert_rgb(&img);
        assert_eq!(inv.get_pixel(0, 0), &Rgb([255, 128, 0]));
        assert_eq!(inv.get_pixel(1, 0), &Rgb([245, 235, 225]));
    }
}
