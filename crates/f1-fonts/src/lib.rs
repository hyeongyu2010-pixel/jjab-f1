//! The fonts of the original (`--kr` and `--num` in `game.css`), one copy for
//! every crate. Sources and licences are in `fonts/README.md`.
//!
//! All three are variable TrueType fonts: Pretendard has a `wght` axis, Saira
//! has `wdth` and `wght`.

/// Pretendard: Korean and UI text.
pub static PRETENDARD: &[u8] = include_bytes!("../fonts/PretendardVariable.ttf");
/// Saira, upright: figures.
pub static SAIRA: &[u8] = include_bytes!("../fonts/Saira[wdth,wght].ttf");
/// Saira, italic.
pub static SAIRA_ITALIC: &[u8] = include_bytes!("../fonts/Saira-Italic[wdth,wght].ttf");
