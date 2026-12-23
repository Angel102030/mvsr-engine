//! El nombre de la paleta que el contenido declara (`color`).
//! Los `gfx/<estilo>.json` la mapean a códigos reales del driver;
//! ningún motor la interpreta — es datos, no render.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorName {
    Black,
    DarkGrey,
    Grey,
    White,
    DarkRed,
    Red,
    DarkGreen,
    Green,
    DarkYellow,
    Yellow,
    DarkBlue,
    Blue,
    DarkMagenta,
    Magenta,
    DarkCyan,
    Cyan,
}
