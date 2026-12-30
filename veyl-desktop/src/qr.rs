//! Reads the QR codes that sites show to set up 2FA, from a picture of one.
//! The picture comes from the clipboard or from the browser extension, and is
//! dropped as soon as it has been read.

use std::io::Cursor;

use veyl_core::{totp::Totp, Secret};
use zeroize::Zeroize;

/// Larger pictures are refused rather than decoded.
const MOST_PIXELS: usize = 4096 * 4096;

const NO_CODE: &str = "That picture has no QR code in it. Take one closer around it.";
const NOT_2FA: &str = "That QR code is not a 2FA setup code.";

/// The 2FA setup link in a picture, as grey levels by row.
pub fn key_in(width: usize, height: usize, grey: &[u8]) -> Result<Secret, &'static str> {
    if width == 0 || height == 0 || width * height > MOST_PIXELS || grey.len() < width * height {
        return Err(NO_CODE);
    }
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| grey[y * width + x]);
    let mut found = false;
    for grid in image.detect_grids() {
        let Ok((_, mut text)) = grid.decode() else { continue };
        found = true;
        let key = Secret::new(text.as_str());
        text.zeroize();
        if Totp::parse(key.expose()).is_ok() {
            return Ok(key);
        }
    }
    Err(if found { NOT_2FA } else { NO_CODE })
}

/// The same, from a picture with four bytes a pixel: red, green, blue, alpha.
pub fn key_in_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Secret, &'static str> {
    if rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return Err(NO_CODE);
    }
    let grey: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| over_white(grey_of(r, g, b), a))
        .collect();
    key_in(width, height, &grey)
}

/// The same, from a PNG file.
pub fn key_in_png(bytes: &[u8]) -> Result<Secret, &'static str> {
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: MOST_PIXELS * 4 });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| NO_CODE)?;
    let size = reader.output_buffer_size().ok_or(NO_CODE)?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(|_| NO_CODE)?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    let channels = frame.color_type.samples();
    let pixels = &pixels[..frame.buffer_size()];
    let grey: Vec<u8> = pixels
        .chunks_exact(frame.line_size)
        .flat_map(|line| line.chunks_exact(channels).take(width))
        .map(|p| match *p {
            [g] => g,
            [g, a] => over_white(g, a),
            [r, g, b] => grey_of(r, g, b),
            [r, g, b, a] => over_white(grey_of(r, g, b), a),
            _ => 255,
        })
        .collect();
    key_in(width, height, &grey)
}

/// The 2FA setup link in a picture on the clipboard.
pub fn key_on_clipboard() -> Result<Secret, &'static str> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|_| "The clipboard is not available right now.")?;
    let image = clipboard.get_image().map_err(|_| {
        "There is no picture on the clipboard. Press Win+Shift+S and drag around the QR code first."
    })?;
    key_in_rgba(image.width, image.height, &image.bytes)
}

fn grey_of(r: u8, g: u8, b: u8) -> u8 {
    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
}

/// See-through pixels count as the white page behind them.
fn over_white(grey: u8, alpha: u8) -> u8 {
    let (g, a) = (u32::from(grey), u32::from(alpha));
    ((g * a + 255 * (255 - a)) / 255) as u8
}

/// `text` drawn as a QR code in a PNG file, for tests.
#[cfg(test)]
pub fn sample_png(text: &str) -> Vec<u8> {
    let (side, grey) = tests::picture(text);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, side as u32, side as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.write_header().unwrap().write_image_data(&grey).unwrap();
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str =
        "otpauth://totp/Trailpost:samrivers?secret=JBSWY3DPEHPK3PXP&issuer=Trailpost";

    /// `text` drawn as a QR code, four pixels a module, with a white edge.
    pub fn picture(text: &str) -> (usize, Vec<u8>) {
        let code = qrcode::QrCode::new(text).unwrap();
        let (modules, scale, margin) = (code.width(), 4, 4);
        let side = (modules + 2 * margin) * scale;
        let mut grey = vec![255; side * side];
        for y in 0..side {
            for x in 0..side {
                let (mx, my) = ((x / scale).wrapping_sub(margin), (y / scale).wrapping_sub(margin));
                if mx < modules && my < modules && code[(mx, my)] == qrcode::Color::Dark {
                    grey[y * side + x] = 0;
                }
            }
        }
        (side, grey)
    }

    #[test]
    fn reads_a_setup_code() {
        let (side, grey) = picture(LINK);
        assert_eq!(key_in(side, side, &grey).unwrap().expose(), LINK);
        // As a PNG, as the extension sends it.
        assert_eq!(key_in_png(&sample_png(LINK)).unwrap().expose(), LINK);
        // And see-through, as some sites draw it.
        let rgba: Vec<u8> = grey.iter().flat_map(|&g| [0, 0, 0, 255 - g]).collect();
        assert_eq!(key_in_rgba(side, side, &rgba).unwrap().expose(), LINK);
    }

    #[test]
    fn other_codes_are_not_taken() {
        let (side, grey) = picture("https://trailpost.example/welcome");
        assert_eq!(key_in(side, side, &grey).unwrap_err(), NOT_2FA);
    }

    #[test]
    fn refuses_pictures_without_one() {
        let blank = vec![255; 200 * 200];
        assert_eq!(key_in(200, 200, &blank).unwrap_err(), NO_CODE);
        assert_eq!(key_in(0, 0, &[]).unwrap_err(), NO_CODE);
        assert_eq!(key_in(10, 10, &[0; 5]).unwrap_err(), NO_CODE, "too few pixels");
        assert_eq!(key_in_png(b"not a picture").unwrap_err(), NO_CODE);
    }
}
