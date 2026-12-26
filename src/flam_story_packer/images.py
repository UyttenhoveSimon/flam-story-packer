"""Écrans 320×240 affichés par la conteuse."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps

SCREEN = (320, 240)
MARGIN = 14
FONTS = (
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
)


def _font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for path in FONTS:
        if Path(path).exists():
            return ImageFont.truetype(path, size)
    return ImageFont.load_default(size)


def _wrap(text: str, font, width: int) -> str:
    lines: list[str] = []
    for word in text.split():
        if lines and font.getlength(f"{lines[-1]} {word}") <= width:
            lines[-1] += f" {word}"
        else:
            lines.append(word)
    return "\n".join(lines)


def title_screen(text: str) -> Image.Image:
    """Titre en blanc sur fond noir, aussi grand que possible."""
    image = Image.new("RGB", SCREEN, "black")
    draw = ImageDraw.Draw(image)
    width, height = SCREEN[0] - 2 * MARGIN, SCREEN[1] - 2 * MARGIN
    for size in range(44, 9, -2):
        font = _font(size)
        label = _wrap(text, font, width)
        box = draw.multiline_textbbox((0, 0), label, font=font, align="center")
        if box[2] - box[0] <= width and box[3] - box[1] <= height:
            break
    position = ((SCREEN[0] - box[0] - box[2]) / 2, (SCREEN[1] - box[1] - box[3]) / 2)
    draw.multiline_text(position, label, "white", font=font, align="center")
    return image


def cover_screen(cover: Image.Image) -> Image.Image:
    """Pochette entière, centrée sur fond noir."""
    return ImageOps.pad(cover.convert("RGB"), SCREEN, color="black")
