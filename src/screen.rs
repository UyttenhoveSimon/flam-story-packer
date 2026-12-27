//! Images de la Flam, au format LIFF.

use std::ffi::OsStr;
use std::path::Path;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};

use crate::audio::run;
use crate::msg;

/// Zone visible sous le bandeau de la Flam.
const SCREEN: (usize, usize) = (320, 212);
const THUMBNAIL: (usize, usize) = (104, 136);
const FONT: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

pub struct Cover {
    pub screen: Vec<u8>,
    pub thumbnail: Vec<u8>,
}

/// Images de couverture, depuis une image ou à défaut le titre.
pub fn cover(image: Option<&Path>, title: &str) -> Result<Cover> {
    let draw = |size| match image {
        Some(image) => Ok(liff(&scale(image, size)?, size)),
        None => text_image(title, size),
    };
    Ok(Cover { screen: draw(SCREEN)?, thumbnail: draw(THUMBNAIL)? })
}

/// Pochette pour l'interface web.
pub fn preview(image: &Path) -> Result<Vec<u8>> {
    let before = ["-nostdin", "-v", "error", "-i"].map(OsStr::new);
    let after = [
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        "scale=160:160:force_original_aspect_ratio=decrease",
        "-c:v",
        "mjpeg",
        "-f",
        "image2pipe",
        "-",
    ];
    let args = before.into_iter().chain([image.as_os_str()]).chain(after.map(OsStr::new));
    Ok(run("ffmpeg", args)?.stdout)
}

pub fn title_screen(title: &str) -> Result<Vec<u8>> {
    text_image(title, SCREEN)
}

fn text_image(text: &str, size: (usize, usize)) -> Result<Vec<u8>> {
    let gray = draw_text(text, size.0, size.1)?;
    let rgb565 = |gray: &u8| {
        let gray = u16::from(*gray);
        (gray >> 3 << 11) | (gray >> 2 << 5) | (gray >> 3)
    };
    Ok(liff(&gray.iter().map(rgb565).collect::<Vec<_>>(), size))
}

/// Pixels RGB565 de l'image entière, centrée sur fond noir.
fn scale(image: &Path, (width, height): (usize, usize)) -> Result<Vec<u16>> {
    let filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    let before = ["-nostdin", "-v", "error", "-i"].map(OsStr::new);
    let after =
        ["-map", "0:v:0", "-frames:v", "1", "-vf", &filter, "-pix_fmt", "rgb565le", "-f", "rawvideo", "-"];
    let pixels = run("ffmpeg", before.into_iter().chain([image.as_os_str()]).chain(after.map(OsStr::new)))
        .with_context(|| image.display().to_string())?
        .stdout;
    ensure!(
        pixels.len() == width * height * 2,
        msg!(
            "image illisible : {}",
            "unreadable image: {}",
            "Bild nicht lesbar: {}",
            "immagine illeggibile: {}",
            image.display()
        )
    );
    Ok(pixels.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect())
}

/// Texte blanc centré sur fond noir, aussi grand que possible.
fn draw_text(text: &str, width: usize, height: usize) -> Result<Vec<u8>> {
    let font = FontRef::try_from_slice(FONT)?;
    let room = width as f32 * 0.92;
    let mut size = height as f32 / 5.0;
    let (lines, font) = loop {
        let scaled = font.as_scaled(PxScale::from(size));
        let lines = wrap(text, room, |s| s.chars().map(|c| scaled.h_advance(scaled.glyph_id(c))).sum());
        let fits = lines.iter().all(|(_, w)| *w <= room)
            && lines.len() as f32 * scaled.height() <= height as f32 * 0.92;
        if fits || size < 8.0 {
            break (lines, scaled);
        }
        size -= 1.0;
    };

    let mut pixels = vec![0u8; width * height];
    let top = (height as f32 - lines.len() as f32 * font.height()) / 2.0;
    for (row, (line, line_width)) in lines.iter().enumerate() {
        let mut x = (width as f32 - line_width) / 2.0;
        let y = top + row as f32 * font.height() + font.ascent();
        for c in line.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(font.scale(), point(x, y));
            x += font.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let origin = outline.px_bounds().min;
            outline.draw(|dx, dy, coverage| {
                let (px, py) = (origin.x as i32 + dx as i32, origin.y as i32 + dy as i32);
                if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                    let pixel = &mut pixels[py as usize * width + px as usize];
                    *pixel = (*pixel).max((coverage.min(1.0) * 255.0) as u8);
                }
            });
        }
    }
    Ok(pixels)
}

fn wrap(text: &str, room: f32, measure: impl Fn(&str) -> f32) -> Vec<(String, f32)> {
    let mut lines: Vec<(String, f32)> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(last) = lines.last_mut() {
            let joined = format!("{} {word}", last.0);
            let width = measure(&joined);
            if width <= room {
                *last = (joined, width);
                continue;
            }
        }
        lines.push((word.to_owned(), measure(word)));
    }
    lines
}

/// Image LIFF opaque.
fn liff(pixels: &[u16], (width, height): (usize, usize)) -> Vec<u8> {
    let mut file = b"liff".to_vec();
    file.extend((width as u32).to_be_bytes());
    file.extend((height as u32).to_be_bytes());
    file.push(0xA2);

    let hash = |c: u16| usize::from((c >> 11) * 7 + (c >> 5 & 63) * 5 + (c & 31) * 3) & 63;
    let mut cache = [None; 64];
    let mut current = None;
    for run in pixels.chunk_by(|a, b| a == b) {
        let color = run[0];
        let [low, high] = color.to_le_bytes();
        match current {
            // Le premier pixel fixe aussi l'opacité.
            None => file.extend([0xFF, low, high, 0xFF]),
            Some(_) if cache[hash(color)] == Some(color) => file.push(hash(color) as u8),
            Some(previous) => match small_change(previous, color) {
                Some(code) => file.push(code),
                None => file.extend([0xFE, low, high]),
            },
        }
        cache[hash(color)] = Some(color);
        current = Some(color);
        // Au-delà de 62 répétitions, l'octet se confondrait avec 0xFE et 0xFF.
        file.extend(run[1..].chunks(62).map(|part| 0xC0 | (part.len() - 1) as u8));
    }
    file.extend([0, 0, 0, 0, 0, 0, 0, 1]);
    file
}

/// Un octet suffit quand chaque composante varie de -2 à +1.
fn small_change(from: u16, to: u16) -> Option<u8> {
    let step = |shift: u16, mask: u16| {
        let change = (to >> shift & mask) as i16 - (from >> shift & mask) as i16;
        (-2..=1).contains(&change).then_some((change + 2) as u8)
    };
    Some(0x40 | step(0, 31)? << 4 | step(5, 63)? << 2 | step(11, 31)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Décodeur écrit d'après la description du format.
    fn decode(file: &[u8]) -> (Vec<u16>, u8) {
        let (mut pixels, mut cache) = (Vec::new(), [0u16; 64]);
        let (mut color, mut alpha) = (0u16, 0);
        let mut data = file[13..file.len() - 8].iter().copied();
        while let Some(code) = data.next() {
            let mut count = 1;
            match code {
                0xFE | 0xFF => {
                    color = u16::from_le_bytes([data.next().unwrap(), data.next().unwrap()]);
                    if code == 0xFF {
                        alpha = data.next().unwrap();
                    }
                }
                0xC0.. => count = (code & 63) + 1,
                0x40..0x80 => {
                    let (b, g, r) = (code >> 4 & 3, code >> 2 & 3, code & 3);
                    let add = |shift: u16, mask: u16, d: u8| {
                        (((color >> shift & mask) + u16::from(d) + mask - 1) & mask) << shift
                    };
                    color = add(0, 31, b) | add(5, 63, g) | add(11, 31, r);
                }
                0x80..0xC0 => panic!("code jamais écrit"),
                _ => color = cache[usize::from(code)],
            }
            cache[usize::from((color >> 11) * 7 + (color >> 5 & 63) * 5 + (color & 31) * 3) & 63] = color;
            pixels.extend(std::iter::repeat_n(color, count.into()));
        }
        (pixels, alpha)
    }

    #[test]
    fn images_decode_to_the_same_pixels() {
        let mut pixels: Vec<u16> = (0..60_000u32).map(|i| (i * i / 7) as u16).collect();
        pixels.extend((0..5_000).map(|i| 0x8410 + (i % 3) * 0x0841));
        pixels.extend([0x1234; 200]);
        let size = (pixels.len(), 1);
        assert_eq!(decode(&liff(&pixels, size)), (pixels, 0xFF));
    }

    #[test]
    fn long_titles_fit() {
        let title = "Les extraordinaires aventures du petit loup qui ne voulait jamais dormir";
        let (width, height) = SCREEN;
        let pixels = draw_text(title, width, height).unwrap();
        assert!(pixels.contains(&255));
        assert!(pixels.chunks(width).all(|row| row[0] == 0 && row[width - 1] == 0));
    }
}
