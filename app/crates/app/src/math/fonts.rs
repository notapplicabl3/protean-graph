//! The math fonts: the KaTeX faces of RaTeX 0.1.15, in the binary as the app's other fonts are
//! (`assets/fonts/FONTS.md`). The engine without its `embed-fonts` feature reads its fonts from a
//! folder (`SvgOptions::font_dir`), so the first formula of a launch writes the faces to one folder
//! in the system's temporary folder, and the engine reads each face from there once, into its own
//! cache for the process. No math font is fetched, and no system font is read for math.

use ratex_font::FontId;
use ratex_types::color::Color;
use ratex_types::display_item::DisplayItem;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder's name in the system's temporary folder: one for each version of the faces.
const FOLDER: &str = "protean-katex-0.1.15";

macro_rules! face {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../../assets/fonts/katex/", $name)),
        )
    };
}

/// The 20 files of the archive's `fonts/` folder, by the names that the engine reads.
const FACES: &[(&str, &[u8])] = &[
    face!("KaTeX_AMS-Regular.ttf"),
    face!("KaTeX_Caligraphic-Bold.ttf"),
    face!("KaTeX_Caligraphic-Regular.ttf"),
    face!("KaTeX_Fraktur-Bold.ttf"),
    face!("KaTeX_Fraktur-Regular.ttf"),
    face!("KaTeX_Main-Bold.ttf"),
    face!("KaTeX_Main-BoldItalic.ttf"),
    face!("KaTeX_Main-Italic.ttf"),
    face!("KaTeX_Main-Regular.ttf"),
    face!("KaTeX_Math-BoldItalic.ttf"),
    face!("KaTeX_Math-Italic.ttf"),
    face!("KaTeX_SansSerif-Bold.ttf"),
    face!("KaTeX_SansSerif-Italic.ttf"),
    face!("KaTeX_SansSerif-Regular.ttf"),
    face!("KaTeX_Script-Regular.ttf"),
    face!("KaTeX_Size1-Regular.ttf"),
    face!("KaTeX_Size2-Regular.ttf"),
    face!("KaTeX_Size3-Regular.ttf"),
    face!("KaTeX_Size4-Regular.ttf"),
    face!("KaTeX_Typewriter-Regular.ttf"),
];

/// The faces that the engine names (`Caligraphic-Bold` has no name in it).
pub(super) const KATEX: [FontId; 19] = [
    FontId::AmsRegular,
    FontId::CaligraphicRegular,
    FontId::FrakturRegular,
    FontId::FrakturBold,
    FontId::MainBold,
    FontId::MainBoldItalic,
    FontId::MainItalic,
    FontId::MainRegular,
    FontId::MathBoldItalic,
    FontId::MathItalic,
    FontId::SansSerifBold,
    FontId::SansSerifItalic,
    FontId::SansSerifRegular,
    FontId::ScriptRegular,
    FontId::Size1Regular,
    FontId::Size2Regular,
    FontId::Size3Regular,
    FontId::Size4Regular,
    FontId::TypewriterRegular,
];

/// The folder that holds the faces, as the engine names it. The first call in a launch writes
/// the faces there and has the engine read each one; a later call returns the same answer.
pub(super) fn folder() -> Result<&'static str, String> {
    static DONE: OnceLock<Result<String, String>> = OnceLock::new();
    DONE.get_or_init(|| ready(&std::env::temp_dir().join(FOLDER)))
        .as_deref()
        .map_err(Clone::clone)
}

/// Writes each face into `dir` that is not there with the same bytes (a whole file at a time,
/// through a name of this process, so two apps at once never read half a file), then has the
/// engine read every face.
fn ready(dir: &Path) -> Result<String, String> {
    let failed = |what: &str, path: &Path, e: std::io::Error| {
        format!("the math fonts: {what} {}: {e}", path.display())
    };
    std::fs::create_dir_all(dir).map_err(|e| failed("cannot make", dir, e))?;
    for (name, bytes) in FACES {
        let path = dir.join(name);
        if std::fs::read(&path).is_ok_and(|held| held == *bytes) {
            continue;
        }
        let part: PathBuf = dir.join(format!("{name}.{}.part", std::process::id()));
        std::fs::write(&part, bytes).map_err(|e| failed("cannot write", &part, e))?;
        std::fs::rename(&part, &path).map_err(|e| failed("cannot write", &path, e))?;
    }
    // The engine keys its cache by the folder's full path.
    let dir = dir
        .canonicalize()
        .map_err(|e| failed("cannot find", dir, e))?;
    let dir = dir
        .to_str()
        .ok_or_else(|| {
            format!(
                "the math fonts: the folder {} has no UTF-8 name",
                dir.display()
            )
        })?
        .to_string();
    // One glyph of each face asks the engine to read all of them now. An ASCII letter never
    // asks for a system font.
    let each: Vec<DisplayItem> = KATEX
        .iter()
        .map(|id| DisplayItem::GlyphPath {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            font: id.as_str().to_string(),
            char_code: u32::from('x'),
            color: Color::BLACK,
        })
        .collect();
    ratex_font_loader::load_fonts_for_items(&dir, &each)?;
    Ok(dir)
}
