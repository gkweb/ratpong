//! Rats-in-space color palette, glyphs, and starfield.

use ratatui::style::Color;

pub const BG_DEEP_SPACE: Color = Color::Rgb(8, 8, 22);
pub const STAR_DIM: Color = Color::Rgb(120, 120, 180);
pub const STAR_BRIGHT: Color = Color::Rgb(220, 220, 255);
pub const NEBULA: Color = Color::Rgb(60, 30, 80);

pub const RAT_LEFT: Color = Color::Rgb(255, 180, 80);
pub const RAT_RIGHT: Color = Color::Rgb(120, 220, 255);
pub const CHEESE: Color = Color::Rgb(255, 220, 80);
pub const CHEESE_TRAIL: Color = Color::Rgb(180, 120, 40);

pub const HUD: Color = Color::Rgb(220, 220, 240);
pub const ACCENT: Color = Color::Rgb(255, 100, 180);

pub const RAT_BANNER: [&str; 5] = [
    r"  ____       _   ____                   ",
    r" |  _ \ __ _| |_|  _ \ ___  _ __   __ _ ",
    r" | |_) / _` | __| |_) / _ \| '_ \ / _` |",
    r" |  _ < (_| | |_|  __/ (_) | | | | (_| |",
    r" |_| \_\__,_|\__|_|   \___/|_| |_|\__, |",
];

/// Sub-rat for splashes. Two whiskers, one tail, very small.
pub const TINY_RAT: &str = "ᘛ⁐̤ᕐᐷ";

pub fn starfield_char(seed: u64) -> (char, Color) {
    let h = splitmix(seed);
    let pick = h % 100;
    if pick < 60 {
        ('.', STAR_DIM)
    } else if pick < 88 {
        ('·', STAR_DIM)
    } else if pick < 97 {
        ('*', STAR_BRIGHT)
    } else {
        ('+', STAR_BRIGHT)
    }
}

pub fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}
