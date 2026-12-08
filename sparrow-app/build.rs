use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(outline_lcd)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && env::var_os("CARGO_FEATURE_VENDORED_FONTS").is_some()
        && let Ok(freetype) = pkg_config::probe_library("freetype2")
    {
        const SOURCE: &str = "src/panel/outline_lcd.c";
        println!("cargo:rerun-if-changed={SOURCE}");
        cc::Build::new()
            .file(SOURCE)
            .includes(freetype.include_paths)
            .compile("sparrow_outline_lcd");
        println!("cargo:rustc-cfg=outline_lcd");
    }

    // include_dir embeds contents; directory tracking also catches additions and removals.
    println!("cargo:rerun-if-changed=resources/scaffolds");
    println!("cargo:rerun-if-changed=../icons/sparrow/sparrow_logo.svg");

    let source = fs::read_to_string("../icons/sparrow/sparrow_logo.svg")
        .expect("read the Sparrow logo");
    let document =
        roxmltree::Document::parse(&source).expect("parse the Sparrow logo");
    let root = document.root_element();
    let group = root
        .children()
        .find(|child| child.has_tag_name("g"))
        .expect("the logo has a group containing its silhouette and facets");
    let view_box = root.attribute("viewBox").expect("the logo has a viewBox");
    let bounds: [f64; 4] = view_box
        .split_ascii_whitespace()
        .map(|value| value.parse().expect("the logo has a numeric viewBox"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("the logo viewBox has four values");
    assert!(bounds.iter().all(|value| value.is_finite()));
    assert!(bounds[2] > 0.0 && bounds[3] > 0.0);

    // Preserve the entire drawing group verbatim, including z-order and stroke joins.
    // The editor title and RDF metadata are outside that group.
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view_box}\"><title>Sparrow</title>{}</svg>",
        &source[group.range()],
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("startup_logo.svg"), svg).expect("write startup logo");

    // Record the original vector fragments separately so a frame evaluator can
    // transform facets without copying or editing path data by hand.
    let mut facets = String::from("pub const PATHS: &[&str] = &[\n");
    let mut geometry =
        String::from("pub const GEOMETRY: &[(&str, [u8; 3], f64)] = &[\n");
    for path in group.descendants().filter(|node| node.has_tag_name("path")) {
        facets.push_str(&format!("    {:?},\n", &source[path.range()]));
        let data = path.attribute("d").expect("logo path data");
        let fill = path.attribute("fill").expect("logo path fill");
        assert_eq!(path.attribute("stroke"), Some(fill));
        assert_eq!(path.attribute("stroke-linejoin"), Some("round"));
        let rgb =
            u32::from_str_radix(fill.strip_prefix('#').expect("logo hex color"), 16)
                .expect("logo RGB color");
        let color = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
        let stroke: f64 = path
            .attribute("stroke-width")
            .expect("logo stroke width")
            .parse()
            .expect("numeric logo stroke width");
        geometry.push_str(&format!("    ({data:?}, {color:?}, {stroke:?}),\n"));
    }
    facets.push_str("];\n");
    fs::write(out.join("startup_logo_facets.rs"), facets)
        .expect("write logo facets");
    geometry.push_str("];\n");
    geometry.push_str(&format!("pub const VIEW_BOX: [f64; 4] = {bounds:?};\n"));
    fs::write(out.join("startup_logo_geometry.rs"), geometry)
        .expect("write animated logo geometry");
}
