//! Images de la Flam : écrans en niveaux de gris (BMP RLE4) et vignette couleur (LIFF).

use std::ffi::OsStr;
use std::path::Path;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};

use crate::audio::run;
use crate::msg;

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
const THUMBNAIL: usize = 104;
const FONT: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

/// Écran et vignette de couverture, depuis une image ou à défaut le titre.
pub fn cover(image: Option<&Path>, title: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let Some(image) = image else {
        let thumbnail = draw_text(title, THUMBNAIL, THUMBNAIL)?;
        let rgb565 = thumbnail.iter().flat_map(|&gray| {
            let gray = u16::from(gray);
            ((gray >> 3 << 11) | (gray >> 2 << 5) | (gray >> 3)).to_le_bytes()
        });
        return Ok((title_screen(title)?, liff(&rgb565.collect::<Vec<_>>())));
    };
    let screen = scale(image, WIDTH, HEIGHT, "gray")?;
    let thumbnail = scale(image, THUMBNAIL, THUMBNAIL, "rgb565le")?;
    Ok((bmp(&screen), liff(&thumbnail)))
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
    Ok(bmp(&draw_text(title, WIDTH, HEIGHT)?))
}

/// Pixels bruts de l'image entière, centrée sur fond noir.
fn scale(image: &Path, width: usize, height: usize, format: &str) -> Result<Vec<u8>> {
    let filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    let before = ["-nostdin", "-v", "error", "-i"].map(OsStr::new);
    let after =
        ["-map", "0:v:0", "-frames:v", "1", "-vf", &filter, "-pix_fmt", format, "-f", "rawvideo", "-"];
    let pixels = run("ffmpeg", before.into_iter().chain([image.as_os_str()]).chain(after.map(OsStr::new)))
        .with_context(|| image.display().to_string())?
        .stdout;
    let depth = if format == "gray" { 1 } else { 2 };
    ensure!(
        pixels.len() == width * height * depth,
        msg!(
            "image illisible : {}",
            "unreadable image: {}",
            "Bild nicht lesbar: {}",
            "immagine illeggibile: {}",
            image.display()
        )
    );
    Ok(pixels)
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

/// BMP 4 bits compressé en RLE, lignes de bas en haut.
fn bmp(gray: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    for (index, row) in gray.chunks(WIDTH).rev().enumerate() {
        if index > 0 {
            data.extend([0, 0]);
        }
        for run in row.chunk_by(|a, b| a >> 4 == b >> 4) {
            for part in run.chunks(255) {
                data.extend([part.len() as u8, (part[0] >> 4) * 0x11]);
            }
        }
    }
    data.extend([0, 1]);

    let offset = 14 + 40 + 16 * 4;
    let mut file = b"BM".to_vec();
    for value in [(offset + data.len()) as u32, 0, offset as u32, 40, WIDTH as u32, HEIGHT as u32] {
        file.extend(value.to_le_bytes());
    }
    file.extend([1, 0, 4, 0]); // 1 plan, 4 bits par pixel
    for value in [2, data.len() as u32, 0, 0, 16, 0] {
        file.extend(value.to_le_bytes());
    }
    for level in 0..16u32 {
        let gray = (level * 255 / 16) as u8;
        file.extend([gray, gray, gray, 0]);
    }
    file.extend(data);
    file
}

fn liff(rgb565: &[u8]) -> Vec<u8> {
    let side = (THUMBNAIL as u32).to_be_bytes();
    let mut file = [b"liff", &side[..], &side[..], &[0xA2]].concat();
    for pixel in rgb565.chunks(2) {
        file.extend([0xFE, pixel[0], pixel[1]]);
    }
    file.extend([0, 0, 0, 0, 0, 0, 0, 1]);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ffmpeg relit nos écrans : le BMP est valide et dans le bon sens.
    #[test]
    fn bmp_is_readable_and_upright() {
        let mut gray = vec![0u8; WIDTH * HEIGHT];
        gray[..WIDTH * 20].fill(255);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("ecran.bmp");
        std::fs::write(&path, bmp(&gray)).unwrap();
        let pixels = scale(&path, WIDTH, HEIGHT, "gray").unwrap();
        assert!(pixels[WIDTH * 5] > 200);
        assert!(pixels[WIDTH * 200] < 20);
    }

    #[test]
    fn long_titles_fit() {
        let title = "Les extraordinaires aventures du petit loup qui ne voulait jamais dormir";
        let pixels = draw_text(title, WIDTH, HEIGHT).unwrap();
        assert!(pixels.contains(&255));
        assert!(pixels.chunks(WIDTH).all(|row| row[0] == 0 && row[WIDTH - 1] == 0));
    }
}
