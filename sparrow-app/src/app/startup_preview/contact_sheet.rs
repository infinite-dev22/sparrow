//! Deterministic splash artwork samples for startup review.
use std::{fmt::Write, path::Path};

use floem::peniko::Color;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Tree},
};

use crate::app::{
    startup::{
        SEGMENT_WIDTH, SplashPalette, TRACK_WIDTH, halo_diameter, progress_offset,
    },
    startup_logo::{EDGE, write_frame_svg},
};

const TILE_WIDTH: u32 = 320;
const TILE_HEIGHT: u32 = 236;
const COLUMNS: u32 = 4;
const CAPTION_HEIGHT: u32 = 36;
const THEME_HEIGHT: u32 = CAPTION_HEIGHT + 2 * TILE_HEIGHT;
const WIDTH: u32 = COLUMNS * TILE_WIDTH;
const HEIGHT: u32 = 2 * THEME_HEIGHT;
const TIMES: [(f64, &str); 8] = [
    (0.0, "0 ms"),
    (0.1, "100 ms"),
    (0.2, "200 ms"),
    (0.4, "400 ms"),
    (0.6, "600 ms"),
    (0.84, "840 ms · light sweep"),
    (0.96, "960 ms · settled"),
    (1.6, "1,600 ms · idle"),
];

pub(super) fn save(
    path: &Path,
    dark: SplashPalette,
    light: SplashPalette,
) -> Result<(), String> {
    render(dark, light)?
        .save_png(path)
        .map_err(|error| error.to_string())
}

fn rgb(color: Color) -> String {
    let rgba = color.to_rgba8();
    format!("#{:02x}{:02x}{:02x}", rgba.r, rgba.g, rgba.b)
}

fn write_tile(
    svg: &mut String,
    time: f64,
    caption: &str,
    accent: &str,
    foreground: &str,
    secondary: &str,
) -> std::fmt::Result {
    let center = f64::from(TILE_WIDTH) / 2.0;
    let logo_y = 89.0;
    for (diameter, amplitude, opacity) in [
        (152.0, 6.0, 0.025),
        (126.0, 4.0, 0.035),
        (102.0, 2.0, 0.045),
    ] {
        let radius = halo_diameter(time, diameter, amplitude) / 2.0;
        writeln!(
            svg,
            r#"<circle cx="{center}" cy="{logo_y}" r="{radius}" fill="{accent}" opacity="{opacity}"/>"#,
        )?;
    }
    writeln!(
        svg,
        r#"<g transform="translate({} {})">"#,
        center - EDGE / 2.0,
        logo_y - EDGE / 2.0,
    )?;
    write_frame_svg(svg, time)?;

    let track_x = center - TRACK_WIDTH / 2.0;
    let segment_x = track_x + progress_offset(time);
    writeln!(
        svg,
        r#"</g>
<text x="{center}" y="28" fill="{secondary}" font-size="13" text-anchor="middle">{caption}</text>
<text x="{center}" y="156" fill="{foreground}" font-size="28" text-anchor="middle">Sparrow</text>
<text x="{center}" y="177" fill="{secondary}" font-size="12" text-anchor="middle">Dart &amp; Flutter IDE</text>
<rect x="{track_x}" y="202" width="{TRACK_WIDTH}" height="2" rx="1" fill="{accent}" opacity="0.14"/>
<rect x="{segment_x}" y="202" width="{SEGMENT_WIDTH}" height="2" rx="1" fill="{accent}"/>"#,
    )
}

fn sheet_svg(
    dark: SplashPalette,
    light: SplashPalette,
) -> Result<String, std::fmt::Error> {
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" font-family="Roboto">"#,
    );
    for (index, (name, colors)) in
        [("Dark", dark), ("Light", light)].into_iter().enumerate()
    {
        let y = index as u32 * THEME_HEIGHT;
        let background = rgb(colors.background);
        let accent = rgb(colors.accent);
        let foreground = rgb(colors.text[0]);
        let secondary = rgb(colors.text[1]);
        writeln!(
            svg,
            r#"<g transform="translate(0 {y})">
<rect width="{WIDTH}" height="{THEME_HEIGHT}" fill="{background}"/>
<text x="18" y="25" fill="{foreground}" font-size="16">{name} startup animation</text>"#,
        )?;
        for (index, &(time, caption)) in TIMES.iter().enumerate() {
            let index = index as u32;
            let x = (index % COLUMNS) * TILE_WIDTH;
            let y = CAPTION_HEIGHT + (index / COLUMNS) * TILE_HEIGHT;
            writeln!(
                svg,
                r#"<g transform="translate({x} {y})">
<rect x="1" y="1" width="318" height="234" fill="none" stroke="{secondary}" stroke-opacity="0.15"/>"#,
            )?;
            write_tile(&mut svg, time, caption, &accent, &foreground, &secondary)?;
            svg.push_str("</g>");
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    Ok(svg)
}

fn render(dark: SplashPalette, light: SplashPalette) -> Result<Pixmap, String> {
    let svg = sheet_svg(dark, light).map_err(|error| error.to_string())?;
    let mut options = Options {
        font_family: "Roboto".into(),
        ..Options::default()
    };
    options.fontdb_mut().load_font_data(
        include_bytes!("../../../../extra/fonts/Roboto/Roboto[wdth,wght].ttf")
            .to_vec(),
    );
    let tree = Tree::from_str(&svg, &options).map_err(|error| error.to_string())?;
    let mut output =
        Pixmap::new(WIDTH, HEIGHT).ok_or("Could not allocate the contact sheet.")?;
    resvg::render(&tree, Transform::identity(), &mut output.as_mut());
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(background: Color, text: Color) -> SplashPalette {
        SplashPalette {
            background,
            accent: Color::from_rgb8(45, 120, 225),
            text: [text; 3],
        }
    }

    #[test]
    fn png_samples_both_themes_and_keeps_the_settled_logo() {
        let dark = palette(Color::from_rgb8(38, 40, 44), Color::WHITE);
        let light = palette(Color::from_rgb8(234, 234, 235), Color::BLACK);
        let png = render(dark, light).unwrap().encode_png().unwrap();
        assert_eq!(png, render(dark, light).unwrap().encode_png().unwrap());
        let image = Pixmap::decode_png(&png).unwrap();
        assert_eq!((image.width(), image.height()), (1280, 1016));
        assert_eq!(image.pixel(3, 3).unwrap().red(), 38);
        assert_eq!(image.pixel(3, THEME_HEIGHT + 3).unwrap().red(), 234);

        let brightly_colored = |column: u32, row: u32| {
            let x = column * TILE_WIDTH;
            let y = CAPTION_HEIGHT + row * TILE_HEIGHT;
            (x + 118..x + 202)
                .flat_map(|x| (y + 47..y + 131).map(move |y| (x, y)))
                .filter(|&(x, y)| {
                    let pixel = image.pixel(x, y).unwrap();
                    pixel.blue() > 170 && pixel.green() > 90 && pixel.red() < 160
                })
                .count()
        };
        let mut initial_frame = String::new();
        write_frame_svg(&mut initial_frame, 0.0).unwrap();
        assert!(initial_frame.matches("<path ").count() >= 27);
        assert!(brightly_colored(2, 1) > 500);
        assert_eq!(brightly_colored(2, 1), brightly_colored(3, 1));
    }
}
