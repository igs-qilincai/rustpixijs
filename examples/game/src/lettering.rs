//! Five columns per glyph. Drawing the letters needs no font files or platform fonts.

use rpixi_core::graphics::GraphicsContext;

use crate::play::{GOAL, Game, LIVES, Phase, WIDTH};

const CREAM: u32 = 0xfff4ce;
const GOLD: u32 = 0xffc958;
const INK: u32 = 0x131938;

fn rows(character: char) -> [u8; 7] {
    match character {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [15, 16, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 25, 21, 19, 19, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        ' ' => [0; 7],
        _ => unreachable!("missing letter {character}"),
    }
}

fn label(g: &GraphicsContext, text: &str, center: f32, y: f32, size: f32, color: u32) {
    let mut x = (center - (text.len() * 6 - 1) as f32 * size * 0.5).round();
    for character in text.chars() {
        for (row, bits) in rows(character).into_iter().enumerate() {
            let mut column = 0;
            while column < 5 {
                let left = column;
                while column < 5 && bits & (16 >> column) != 0 {
                    column += 1;
                }
                if column > left {
                    g.rect(
                        x + left as f32 * size,
                        y + row as f32 * size,
                        (column - left) as f32 * size,
                        size,
                    );
                }
                column += 1;
            }
        }
        x += 6.0 * size;
    }
    g.fill(color);
}

pub fn draw(g: &GraphicsContext, game: &Game) {
    g.clear();
    let score = format!("{:02} / {GOAL}", game.caught);
    if game.phase == Phase::Sailing {
        label(g, &score, 86.0, 22.0, 3.0, GOLD);
        for i in 0..LIVES {
            let x = 684.0 + 36.0 * f32::from(i);
            let color = if i < game.lives { 0xff7270 } else { 0x44517a };
            g.poly(
                [
                    x,
                    26.,
                    x + 4.,
                    22.,
                    x + 9.,
                    22.,
                    x + 12.,
                    26.,
                    x + 15.,
                    22.,
                    x + 20.,
                    22.,
                    x + 24.,
                    26.,
                    x + 24.,
                    33.,
                    x + 12.,
                    44.,
                    x,
                    33.,
                ],
                true,
            )
            .fill(color);
        }
        return;
    }

    let (heading, action) = match game.phase {
        Phase::Title => ("LANTERN BAY", "TAP TO SAIL"),
        Phase::Won => ("SAFE HARBOR", "SAIL AGAIN"),
        Phase::Lost => ("NIGHT FALLS", "TAP TO RETRY"),
        Phase::Sailing => unreachable!(),
    };
    let center = WIDTH / 2.0;
    label(g, heading, center, 125.0, 7.0, INK);
    label(g, heading, center, 120.0, 7.0, CREAM);
    let detail = if game.phase == Phase::Title {
        format!("CATCH {GOAL} LIGHTS")
    } else {
        format!("SAVED {score}")
    };
    label(g, &detail, center, 193.0, 3.0, GOLD);
    g.round_rect(center - 137., 246., 274., 56., 28.)
        .fill(0xb1454d);
    g.round_rect(center - 137., 240., 274., 56., 28.).fill(GOLD);
    label(g, action, center, 257.0, 3.0, INK);
    label(g, "MOVE OR DRAG TO STEER", center, 326., 2., CREAM);
}
