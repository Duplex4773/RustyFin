use std::{env, fmt::Write, fs, path::PathBuf};
use ttf_parser::{Face, OutlineBuilder};

#[derive(Default)]
struct SvgPath(String);

impl OutlineBuilder for SvgPath {
    fn move_to(&mut self, x: f32, y: f32) {
        write!(self.0, "M{x} {y}").unwrap();
    }

    fn line_to(&mut self, x: f32, y: f32) {
        write!(self.0, "L{x} {y}").unwrap();
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        write!(self.0, "Q{x1} {y1} {x} {y}").unwrap();
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        write!(self.0, "C{x1} {y1} {x2} {y2} {x} {y}").unwrap();
    }

    fn close(&mut self) {
        self.0.push('Z');
    }
}

fn main() {
    const FONT: &str = "assets/fonts/RustyFinDesktopIcons.ttf";
    const GLYPHS: &str = "assets/fonts/glyphs.txt";
    println!("cargo:rerun-if-changed={FONT}");
    println!("cargo:rerun-if-changed={GLYPHS}");
    let bytes = fs::read(FONT).expect("bundled icon font");
    let face = Face::parse(&bytes, 0).expect("valid icon font");
    let em = face.units_per_em();
    let mut source = String::from(
        "pub(crate) fn desktop_icon_outline(code: &str) -> Option<&'static str> { match code {\n",
    );
    for line in fs::read_to_string(GLYPHS).expect("icon manifest").lines() {
        let hex = line.split_whitespace().next().expect("icon code point");
        let code = char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap();
        let mut path = SvgPath::default();
        face.outline_glyph(face.glyph_index(code).expect("listed icon"), &mut path)
            .expect("icon outline");
        // The source font has square advances. Preserve its optical centring and
        // convert the font's upward y axis to SVG's downward y axis.
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {em} {em}"><path transform="translate(0 {em}) scale(1 -1)" d="{}"/></svg>"#,
            path.0
        );
        writeln!(source, "\"\\u{{{hex}}}\" => Some({svg:?}),").unwrap();
    }
    source.push_str("_ => None, } }");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("desktop_icon_paths.rs"), source).unwrap();
}
