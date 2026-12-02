//! A tiny vector font shared by fields that need quiet technical labels.
//!
//! Glyphs are five rows of three bits. Text is drawn as axis-aligned quads, so
//! it needs neither a texture atlas nor a font asset in the shippable binary.

use windows_sys::Win32::Graphics::OpenGL::*;

const GLYPH_WIDTH: usize = 3;
const ADVANCE_GLYPHS: f32 = 4.0;

pub(super) fn text_width(text: &str, scale: f32) -> f32 {
    text.chars().count() as f32 * ADVANCE_GLYPHS * scale
}

/// Draws uppercase technical text in the current OpenGL colour.
///
/// # Safety
///
/// The caller must have a current OpenGL context and a compatible projection.
pub(super) unsafe fn draw_vector_text(text: &str, left: f32, top: f32, scale: f32) {
    let advance = scale * ADVANCE_GLYPHS;
    unsafe {
        glBegin(GL_QUADS);
        for (character_index, character) in text.chars().enumerate() {
            let rows = glyph_rows(character);
            let glyph_left = left + character_index as f32 * advance;
            for (row_index, row) in rows.into_iter().enumerate() {
                for column_index in 0..GLYPH_WIDTH {
                    if row & (1 << (GLYPH_WIDTH - column_index - 1)) == 0 {
                        continue;
                    }
                    let x = glyph_left + column_index as f32 * scale;
                    let y = top + row_index as f32 * scale;
                    glVertex2f(x, y);
                    glVertex2f(x + scale, y);
                    glVertex2f(x + scale, y + scale);
                    glVertex2f(x, y + scale);
                }
            }
        }
        glEnd();
    }
}

fn glyph_rows(character: char) -> [u8; 5] {
    match character.to_ascii_uppercase() {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b101, 0b111, 0b111, 0b111, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        '=' => [0b000, 0b111, 0b000, 0b111, 0b000],
        '(' => [0b001, 0b010, 0b010, 0b010, 0b001],
        ')' => [0b100, 0b010, 0b010, 0b010, 0b100],
        _ => [0; 5],
    }
}

#[cfg(test)]
mod tests {
    use super::glyph_rows;

    #[test]
    fn every_hud_character_has_a_glyph() {
        for character in "THREE BODY FIELD T+0123456789.SEED MASS ENERGY DRIFT MIN SEP HIERARCHICAL WIDE WILD CHOREO EJECTION COLLISION /".chars() {
            if character == ' ' {
                continue;
            }
            assert_ne!(glyph_rows(character), [0; 5], "missing {character}");
        }
    }
}
