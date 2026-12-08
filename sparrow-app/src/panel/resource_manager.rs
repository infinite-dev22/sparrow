//! Real Flutter assets and Android wrapper resources, with module and variant grouping.
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
mod asset_group;
mod asset_rename;
mod image_edit;
mod launcher_icons;
pub(super) mod project_changes;
mod splash_preview;
mod splash_screens;
mod view;

use asset_group::{
    AssetGroup, edit_manifest, group_files, manifest_path, resolution_variant,
};
use asset_rename::{AssetRenamePlan, preview_asset_rename};

pub use view::panel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Asset,
    Drawable,
    Color,
    Layout,
    MipMap,
    String,
    Font,
}
impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Asset => "Assets",
            Self::Drawable => "Drawable",
            Self::Color => "Color",
            Self::Layout => "Layout",
            Self::MipMap => "Mip Map",
            Self::String => "String",
            Self::Font => "Fonts",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Variant {
    pub path: PathBuf,
    pub qualifier: String,
    pub value: String,
    pub line: u32,
    pub stamp: Option<(std::time::SystemTime, u64)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Resource {
    pub module: String,
    pub kind: Kind,
    pub name: String,
    pub variants: Vec<Variant>,
}
#[derive(Clone, Default, PartialEq)]
struct Inventory {
    resources: Vec<Resource>,
    error: String,
}
fn walk(path: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 20 || out.len() > 30_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some(
                    "build"
                        | ".gradle"
                        | ".dart_tool"
                        | ".git"
                        | "Pods"
                        | "node_modules"
                        | "target"
                )
            ) {
                walk(&path, out, depth + 1);
            }
        } else if kind.is_file() {
            out.push(path);
        }
    }
}
fn resolution_scale(name: &str) -> Option<&str> {
    let value = name.strip_suffix('x')?.parse::<f64>().ok()?;
    (value.is_finite() && value > 0.0).then_some(name)
}

fn declared(root: &Path, path: &str, resolution_aware: bool) -> Vec<PathBuf> {
    let path = root.join(path);
    let mut files = Vec::new();
    if path.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&path) {
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_file() {
                    files.push(entry.path());
                } else if resolution_aware
                    && kind.is_dir()
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| resolution_scale(name).is_some())
                    && let Ok(variants) = std::fs::read_dir(entry.path()) {
                        for variant in variants.flatten() {
                            if variant.file_type().is_ok_and(|kind| kind.is_file()) {
                                files.push(variant.path());
                            }
                        }
                    }
            }
        }
    } else {
        if path.is_file() {
            files.push(path.clone());
        }
        if resolution_aware
            && let (Some(parent), Some(file_name)) =
                (path.parent(), path.file_name())
                && let Ok(entries) = std::fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                            || !entry
                                .file_name()
                                .to_str()
                                .is_some_and(|name| resolution_scale(name).is_some())
                        {
                            continue;
                        }
                        let variant = entry.path().join(file_name);
                        if std::fs::symlink_metadata(&variant)
                            .is_ok_and(|metadata| metadata.is_file())
                        {
                            files.push(variant);
                        }
                    }
                }
    }
    files
}
pub fn scan(root: &Path) -> Result<Vec<Resource>, String> {
    let mut grouped = BTreeMap::<(String, Kind, String), Vec<Variant>>::new();
    let pubspec = std::fs::read_to_string(root.join("pubspec.yaml"))
        .map_err(|e| e.to_string())?;
    let yaml: serde_yaml::Value =
        serde_yaml::from_str(&pubspec).map_err(|e| format!("pubspec.yaml: {e}"))?;
    let module = yaml["name"].as_str().unwrap_or("Flutter").to_string();
    for asset in yaml["flutter"]["assets"]
        .as_sequence()
        .into_iter()
        .flatten()
    {
        let value = asset.as_str().or_else(|| asset["path"].as_str());
        let Some(value) = value else { continue };
        for path in declared(root, value, true) {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let (name, qualifier) = match resolution_variant(relative) {
                Some((base, scale)) => {
                    (manifest_path(&base), format!("Flutter asset · {scale}"))
                }
                None => (manifest_path(relative), "Flutter asset".into()),
            };
            grouped
                .entry((module.clone(), Kind::Asset, name))
                .or_default()
                .push(Variant {
                    qualifier,
                    path,
                    value: String::new(),
                    line: 0,
                    stamp: None,
                });
        }
    }
    for font in yaml["flutter"]["fonts"].as_sequence().into_iter().flatten() {
        for face in font["fonts"].as_sequence().into_iter().flatten() {
            if let Some(value) = face["asset"].as_str() {
                for path in declared(root, value, false) {
                    let weight = face["weight"].as_u64().unwrap_or(400);
                    let style = face["style"].as_str().unwrap_or("normal");
                    grouped
                        .entry((
                            module.clone(),
                            Kind::Font,
                            font["family"].as_str().unwrap_or(value).into(),
                        ))
                        .or_default()
                        .push(Variant {
                            path,
                            qualifier: format!("weight {weight} · {style}"),
                            value: String::new(),
                            line: 0,
                            stamp: None,
                        });
                }
            }
        }
    }
    let mut android = Vec::new();
    walk(&root.join("android"), &mut android, 0);
    for path in android {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let components = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        let Some(res) = components.iter().position(|c| c == "res") else {
            continue;
        };
        if components.len() != res + 3 {
            continue;
        }
        let qualifier = &components[res + 1];
        let folder = qualifier.split('-').next().unwrap_or(qualifier);
        let module = components[..res.saturating_sub(2)].join("/");
        if folder == "values" {
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(xml) = roxmltree::Document::parse(&source) else {
                continue;
            };
            for node in xml
                .root_element()
                .children()
                .filter(|node| node.is_element())
            {
                let kind = match node.tag_name().name() {
                    "color" => Kind::Color,
                    "string" | "plurals" | "string-array" => Kind::String,
                    _ => continue,
                };
                let Some(name) = node.attribute("name") else {
                    continue;
                };
                let value = node
                    .descendants()
                    .filter(|node| node.is_text())
                    .filter_map(|n| n.text())
                    .collect::<Vec<_>>()
                    .join("");
                let line = source[..node.range().start]
                    .bytes()
                    .filter(|b| *b == b'\n')
                    .count() as u32;
                grouped
                    .entry((module.clone(), kind, name.into()))
                    .or_default()
                    .push(Variant {
                        path: path.clone(),
                        qualifier: qualifier.clone(),
                        value,
                        line,
                        stamp: None,
                    });
            }
        } else {
            let kind = match folder {
                "drawable" => Kind::Drawable,
                "mipmap" => Kind::MipMap,
                "layout" => Kind::Layout,
                "font" => Kind::Font,
                "color" => Kind::Color,
                _ => continue,
            };
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            grouped
                .entry((module, kind, name))
                .or_default()
                .push(Variant {
                    path,
                    qualifier: qualifier.clone(),
                    value: String::new(),
                    line: 0,
                    stamp: None,
                });
        }
    }
    Ok(grouped
        .into_iter()
        .map(|((module, kind, name), mut variants)| {
            variants.sort_by(|a, b| {
                a.qualifier.cmp(&b.qualifier).then(a.path.cmp(&b.path))
            });
            variants.dedup_by(|a, b| a.path == b.path && a.line == b.line);
            for variant in &mut variants {
                variant.stamp = std::fs::metadata(&variant.path)
                    .ok()
                    .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
            }
            Resource {
                module,
                kind,
                name,
                variants,
            }
        })
        .collect())
}
fn color(value: &str) -> Option<floem::peniko::Color> {
    let value = value.trim().strip_prefix('#')?;
    let n = u32::from_str_radix(value, 16).ok()?;
    let [r, g, b, a] = match value.len() {
        4 => [
            ((n >> 8) & 15) as u8 * 17,
            ((n >> 4) & 15) as u8 * 17,
            (n & 15) as u8 * 17,
            ((n >> 12) & 15) as u8 * 17,
        ],
        3 => [
            ((n >> 8) & 15) as u8 * 17,
            ((n >> 4) & 15) as u8 * 17,
            (n & 15) as u8 * 17,
            255,
        ],
        6 => [(n >> 16) as u8, (n >> 8) as u8, n as u8, 255],
        8 => [(n >> 16) as u8, (n >> 8) as u8, n as u8, (n >> 24) as u8],
        _ => return None,
    };
    Some(floem::peniko::Color::from_rgba8(r, g, b, a))
}
fn vector(path: &Path) -> Option<String> {
    drawable_svg(path, 0)
}
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}
fn svg_color(value: &str) -> Option<String> {
    let value = match value {
        "@android:color/white" => "#FFFFFF",
        "@android:color/black" => "#000000",
        "@android:color/transparent" => "#00000000",
        other => other,
    };
    let color = color(value)?;
    let rgba = color.to_rgba8();
    let (r, g, b, a) = (rgba.r, rgba.g, rgba.b, rgba.a);
    Some(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
}
fn drawable_svg(path: &Path, depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    let source = std::fs::read_to_string(path).ok()?;
    let doc = roxmltree::Document::parse(&source).ok()?;
    let root = doc.root_element();
    const A: &str = "http://schemas.android.com/apk/res/android";
    fn number(node: roxmltree::Node<'_, '_>, key: &str, default: f64) -> f64 {
        node.attribute((A, key))
            .and_then(|s| {
                s.trim_end_matches("dp")
                    .trim_end_matches("px")
                    .parse::<f64>()
                    .ok()
            })
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }
    fn paint(
        node: roxmltree::Node<'_, '_>,
        key: &str,
        path: &Path,
    ) -> Option<String> {
        let value = node.attribute((A, key))?;
        if let Some(name) = value.strip_prefix("@color/") {
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            let res = path.parent()?.parent()?;
            for entry in std::fs::read_dir(res.join("values")).ok()?.flatten() {
                if let Ok(text) = std::fs::read_to_string(entry.path())
                    && let Ok(doc) = roxmltree::Document::parse(&text)
                        && let Some(value) = doc
                            .descendants()
                            .find(|n| {
                                n.has_tag_name("color")
                                    && n.attribute("name") == Some(name)
                            })
                            .and_then(|n| n.text())
                            .and_then(svg_color)
                        {
                            return Some(value);
                        }
            }
            None
        } else {
            svg_color(value)
        }
    }
    fn referenced(reference: &str, path: &Path, depth: usize) -> Option<String> {
        use base64::Engine;
        let (kind, name) = reference.strip_prefix('@')?.split_once('/')?;
        if !matches!(kind, "drawable" | "mipmap")
            || name.is_empty()
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        let res = path.parent()?.parent()?;
        let mut folders = vec![res.join(kind)];
        if path.parent()?.file_name()?.to_str()?.starts_with(kind) {
            folders.insert(0, path.parent()?.to_path_buf());
        }
        for dir in std::fs::read_dir(res).ok()?.flatten() {
            if dir
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("{kind}-"))
            {
                folders.push(dir.path());
            }
        }
        for folder in folders {
            for ext in ["xml", "png", "webp", "jpg", "jpeg"] {
                let file = folder.join(format!("{name}.{ext}"));
                if !file.is_file() {
                    continue;
                }
                if ext == "xml" {
                    return drawable_svg(&file, depth + 1);
                }
                if std::fs::metadata(&file).ok()?.len() > 8 * 1024 * 1024 {
                    return None;
                }
                let bytes = std::fs::read(file).ok()?;
                let mime = if ext == "jpg" { "jpeg" } else { ext };
                return Some(format!(
                    "<image width=\"24\" height=\"24\" href=\"data:image/{mime};base64,{}\" preserveAspectRatio=\"xMidYMid meet\"/>",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                ));
            }
        }
        None
    }
    fn render(
        node: roxmltree::Node<'_, '_>,
        path: &Path,
        depth: usize,
    ) -> Option<String> {
        let children = || {
            let mut body = String::new();
            let mut clips = 0;
            for child in node.children().filter(|n| n.is_element()) {
                if child.has_tag_name("clip-path") {
                    let id = format!("clip{}", child.range().start);
                    if let Some(data) = child.attribute((A, "pathData")) {
                        body.push_str(&format!("<defs><clipPath id=\"{id}\"><path d=\"{}\"/></clipPath></defs><g clip-path=\"url(#{id})\">",xml_escape(data)));
                        clips += 1;
                    }
                } else if let Some(fragment) = render(child, path, depth) {
                    body.push_str(&fragment);
                }
            }
            body.push_str(&"</g>".repeat(clips));
            body
        };
        let content = || {
            if let Some(reference) = node.attribute((A, "drawable")) {
                if let Some(value) = paint(node, "drawable", path) {
                    return Some(format!(
                        "<rect width=\"24\" height=\"24\" fill=\"{value}\"/>"
                    ));
                }
                return referenced(reference, path, depth);
            }
            Some(children())
        };
        match node.tag_name().name() {
            "vector" => Some(format!(
                "<g opacity=\"{}\">{}</g>",
                number(node, "alpha", 1.0).clamp(0.0, 1.0),
                children()
            )),
            "group" => Some(format!(
                "<g transform=\"translate({} {}) translate({} {}) rotate({}) scale({} {}) translate({} {})\">{}</g>",
                number(node, "translateX", 0.0),
                number(node, "translateY", 0.0),
                number(node, "pivotX", 0.0),
                number(node, "pivotY", 0.0),
                number(node, "rotation", 0.0),
                number(node, "scaleX", 1.0),
                number(node, "scaleY", 1.0),
                -number(node, "pivotX", 0.0),
                -number(node, "pivotY", 0.0),
                children()
            )),
            "path" => Some(format!(
                "<path d=\"{}\" fill=\"{}\" fill-opacity=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-opacity=\"{}\" fill-rule=\"{}\"/>",
                xml_escape(node.attribute((A, "pathData"))?),
                paint(node, "fillColor", path).unwrap_or_else(|| "none".into()),
                number(node, "fillAlpha", 1.0).clamp(0.0, 1.0),
                paint(node, "strokeColor", path).unwrap_or_else(|| "none".into()),
                number(node, "strokeWidth", 0.0),
                number(node, "strokeAlpha", 1.0).clamp(0.0, 1.0),
                if node.attribute((A, "fillType")) == Some("evenOdd") {
                    "evenodd"
                } else {
                    "nonzero"
                }
            )),
            "shape" => {
                let mut solid = node
                    .children()
                    .find(|n| n.has_tag_name("solid"))
                    .and_then(|n| paint(n, "color", path))
                    .unwrap_or_else(|| "none".into());
                let mut defs = String::new();
                if let Some(gradient) =
                    node.children().find(|n| n.has_tag_name("gradient"))
                {
                    let id = format!("gradient{}", gradient.range().start);
                    let start = paint(gradient, "startColor", path)?;
                    let end = paint(gradient, "endColor", path)?;
                    let center = paint(gradient, "centerColor", path)
                        .map(|c| {
                            format!("<stop offset=\"0.5\" stop-color=\"{c}\"/>")
                        })
                        .unwrap_or_default();
                    let stops = format!(
                        "<stop offset=\"0\" stop-color=\"{start}\"/>{center}<stop offset=\"1\" stop-color=\"{end}\"/>"
                    );
                    let definition = if gradient.attribute((A, "type"))
                        == Some("sweep")
                    {
                        let middle = paint(gradient, "centerColor", path);
                        let rgba = |s: &str| {
                            u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
                        };
                        let first = rgba(&start)?;
                        let last = rgba(&end)?;
                        let mid = middle.as_deref().and_then(rgba);
                        let mut wedges = String::new();
                        let cx = number(gradient, "centerX", 0.5) * 24.0;
                        let cy = number(gradient, "centerY", 0.5) * 24.0;
                        for i in 0..256 {
                            let t = i as f64 / 255.0;
                            let (a, b, t) = if let Some(mid) = mid {
                                if t < 0.5 {
                                    (first, mid, t * 2.0)
                                } else {
                                    (mid, last, (t - 0.5) * 2.0)
                                }
                            } else {
                                (first, last, t)
                            };
                            let mut result = 0u32;
                            for shift in [24, 16, 8, 0] {
                                let a = ((a >> shift) & 255) as f64;
                                let b = ((b >> shift) & 255) as f64;
                                result |=
                                    ((a + (b - a) * t).round() as u32) << shift;
                            }
                            let a = i as f64 * std::f64::consts::TAU / 256.0;
                            let b =
                                (i as f64 + 1.05) * std::f64::consts::TAU / 256.0;
                            wedges.push_str(&format!("<path d=\"M{cx},{cy} L{},{} L{},{} Z\" fill=\"#{result:08X}\"/>",cx+48.0*a.cos(),cy+48.0*a.sin(),cx+48.0*b.cos(),cy+48.0*b.sin()));
                        }
                        format!(
                            "<pattern id=\"{id}\" width=\"24\" height=\"24\" patternUnits=\"userSpaceOnUse\">{wedges}</pattern>"
                        )
                    } else if gradient.attribute((A, "type")) == Some("radial") {
                        format!(
                            "<radialGradient id=\"{id}\" cx=\"{}\" cy=\"{}\" r=\"{}\">{stops}</radialGradient>",
                            number(gradient, "centerX", 0.5),
                            number(gradient, "centerY", 0.5),
                            number(gradient, "gradientRadius", 12.0) / 24.0
                        )
                    } else {
                        let angle = number(gradient, "angle", 0.0).to_radians();
                        let dx = angle.cos() * 0.5;
                        let dy = -angle.sin() * 0.5;
                        format!(
                            "<linearGradient id=\"{id}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{stops}</linearGradient>",
                            0.5 - dx,
                            0.5 - dy,
                            0.5 + dx,
                            0.5 + dy
                        )
                    };
                    defs = format!("<defs>{definition}</defs>");
                    solid = format!("url(#{id})");
                }
                let stroke = node.children().find(|n| n.has_tag_name("stroke"));
                let edge = stroke
                    .and_then(|n| paint(n, "color", path))
                    .unwrap_or_else(|| "none".into());
                let width = stroke.map(|n| number(n, "width", 0.0)).unwrap_or(0.0);
                if node.attribute((A, "shape")) == Some("oval") {
                    Some(format!(
                        "{defs}<ellipse cx=\"12\" cy=\"12\" rx=\"11\" ry=\"11\" fill=\"{solid}\" stroke=\"{edge}\" stroke-width=\"{width}\"/>"
                    ))
                } else {
                    let radius = node
                        .children()
                        .find(|n| n.has_tag_name("corners"))
                        .map(|n| number(n, "radius", 0.0))
                        .unwrap_or(0.0);
                    let corners =
                        node.children().find(|n| n.has_tag_name("corners"));
                    let r = |key| {
                        corners
                            .map(|n| number(n, key, radius))
                            .unwrap_or(radius)
                            .clamp(0.0, 12.0)
                    };
                    let (tl, tr, br, bl) = (
                        r("topLeftRadius"),
                        r("topRightRadius"),
                        r("bottomRightRadius"),
                        r("bottomLeftRadius"),
                    );
                    Some(format!(
                        "{defs}<path d=\"M{tl},0 H{} Q24,0 24,{tr} V{} Q24,24 {},24 H{bl} Q0,24 0,{} V{tl} Q0,0 {tl},0 Z\" fill=\"{solid}\" stroke=\"{edge}\" stroke-width=\"{width}\"/>",
                        24.0 - tr,
                        24.0 - br,
                        24.0 - br,
                        24.0 - bl
                    ))
                }
            }
            "layer-list" => Some(children()),
            "selector" => node
                .children()
                .find(|n| {
                    n.has_tag_name("item")
                        && n.attributes().all(|a| !a.name().starts_with("state_"))
                })
                .or_else(|| node.children().find(|n| n.has_tag_name("item")))
                .and_then(|n| render(n, path, depth)),
            "item" | "inset" => {
                let inset = node.has_tag_name("inset");
                let all = number(node, "inset", 0.0);
                let l = number(node, if inset { "insetLeft" } else { "left" }, all);
                let t = number(node, if inset { "insetTop" } else { "top" }, all);
                let r =
                    number(node, if inset { "insetRight" } else { "right" }, all);
                let b =
                    number(node, if inset { "insetBottom" } else { "bottom" }, all);
                Some(format!(
                    "<svg x=\"{l}\" y=\"{t}\" width=\"{}\" height=\"{}\" viewBox=\"0 0 24 24\" preserveAspectRatio=\"none\">{}</svg>",
                    (24.0 - l - r).max(0.0),
                    (24.0 - t - b).max(0.0),
                    content()?
                ))
            }
            "bitmap" => {
                let gravity = node.attribute((A, "gravity")).unwrap_or("center");
                let align = if gravity.contains("fill") {
                    "none".to_string()
                } else {
                    format!(
                        "{}{} meet",
                        if gravity.contains("left") {
                            "xMin"
                        } else if gravity.contains("right") {
                            "xMax"
                        } else {
                            "xMid"
                        },
                        if gravity.contains("top") {
                            "YMin"
                        } else if gravity.contains("bottom") {
                            "YMax"
                        } else {
                            "YMid"
                        }
                    )
                };
                referenced(node.attribute((A, "src"))?, path, depth)
                    .map(|s| s.replace("xMidYMid meet", &align))
            }
            _ => None,
        }
    }
    let body = render(root, path, depth)?;
    let width = number(root, "viewportWidth", 24.0).max(1.0);
    let height = number(root, "viewportHeight", 24.0).max(1.0);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\">{body}</svg>"
    ))
}
#[derive(Clone, Copy)]
struct ManifestLine {
    start: usize,
    content_end: usize,
    end: usize,
}

fn manifest_lines(source: &str) -> Vec<ManifestLine> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            let content_end = if index > start && bytes[index - 1] == b'\r' {
                index - 1
            } else {
                index
            };
            lines.push(ManifestLine {
                start,
                content_end,
                end: index + 1,
            });
            start = index + 1;
        }
    }
    if start < source.len() {
        lines.push(ManifestLine {
            start,
            content_end: source.len(),
            end: source.len(),
        });
    }
    lines
}

fn manifest_line_text(source: &str, line: ManifestLine) -> &str {
    &source[line.start..line.content_end]
}

fn manifest_newline(source: &str) -> &'static str {
    source
        .find('\n')
        .map(|index| {
            if index > 0 && source.as_bytes()[index - 1] == b'\r' {
                "\r\n"
            } else {
                "\n"
            }
        })
        .unwrap_or("\n")
}

fn line_indent(line: &str) -> usize {
    line.bytes().take_while(|byte| *byte == b' ').count()
}

fn is_mapping_key(line: &str, indent: usize, key: &str) -> bool {
    if line_indent(line) != indent {
        return false;
    }
    line[indent..]
        .strip_prefix(key)
        .is_some_and(|rest| rest.starts_with(':'))
}

fn mapping_value<'a>(line: &'a str, indent: usize, key: &str) -> Option<&'a str> {
    line[indent..]
        .strip_prefix(key)?
        .strip_prefix(':')
        .map(str::trim)
}

fn mapping_end(
    source: &str,
    lines: &[ManifestLine],
    start: usize,
    indent: usize,
) -> usize {
    (start + 1..lines.len())
        .find(|index| {
            let line = manifest_line_text(source, lines[*index]);
            let trimmed = line.trim_start();
            !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && line_indent(line) <= indent
        })
        .unwrap_or(lines.len())
}

fn yaml_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn yaml_scalar_end(value: &str) -> Option<usize> {
    let first = value.as_bytes().first().copied()?;
    match first {
        b'\'' => {
            let bytes = value.as_bytes();
            let mut index = 1;
            while index < bytes.len() {
                if bytes[index] == b'\'' {
                    if bytes.get(index + 1) == Some(&b'\'') {
                        index += 2;
                    } else {
                        return Some(index + 1);
                    }
                } else {
                    index += 1;
                }
            }
            None
        }
        b'"' => {
            let bytes = value.as_bytes();
            let mut index = 1;
            while index < bytes.len() {
                match bytes[index] {
                    b'\\' => index += 2,
                    b'"' => return Some(index + 1),
                    _ => index += 1,
                }
            }
            None
        }
        _ => {
            let end = value.find(" #").unwrap_or(value.len());
            Some(value[..end].trim_end().len())
        }
    }
}

fn asset_entry(
    source: &str,
    line: ManifestLine,
    indent: usize,
) -> Option<(String, usize, usize)> {
    let text = manifest_line_text(source, line);
    let rest = text.get(indent..)?.strip_prefix('-')?;
    let leading = rest.len() - rest.trim_start().len();
    let scalar_start = indent + 1 + leading;
    let scalar = text.get(scalar_start..)?;
    let scalar_end = yaml_scalar_end(scalar)?;
    let parsed: serde_yaml::Value =
        serde_yaml::from_str(&scalar[..scalar_end]).ok()?;
    Some((
        parsed.as_str()?.to_string(),
        scalar_start,
        scalar_start + scalar_end,
    ))
}

fn insert_after_line(source: &str, line: ManifestLine, text: &str) -> String {
    let ending = if line.end > line.content_end {
        &source[line.content_end..line.end]
    } else {
        manifest_newline(source)
    };
    let mut updated =
        String::with_capacity(source.len() + text.len() + ending.len());
    updated.push_str(&source[..line.end]);
    if line.end == line.content_end {
        updated.push_str(ending);
    }
    updated.push_str(text);
    if line.end > line.content_end {
        updated.push_str(ending);
    }
    updated.push_str(&source[line.end..]);
    updated
}

fn insert_before_line(source: &str, line: ManifestLine, text: &str) -> String {
    let mut updated = String::with_capacity(source.len() + text.len());
    updated.push_str(&source[..line.start]);
    updated.push_str(text);
    updated.push_str(&source[line.start..]);
    updated
}

fn append_lines(source: &str, additions: &[String]) -> String {
    let newline = manifest_newline(source);
    let has_trailing_newline = source.ends_with('\n');
    let mut updated =
        String::with_capacity(source.len() + additions.join(newline).len() + 8);
    updated.push_str(source);
    if !source.is_empty() && !has_trailing_newline {
        updated.push_str(newline);
    }
    updated.push_str(&additions.join(newline));
    if has_trailing_newline {
        updated.push_str(newline);
    }
    updated
}

fn edit_pubspec_asset(
    source: &str,
    old_path: Option<&str>,
    new_path: Option<&str>,
) -> Result<String, String> {
    let doc: serde_yaml::Value =
        serde_yaml::from_str(source).map_err(|error| error.to_string())?;
    let lines = manifest_lines(source);
    let flutter_value = doc.get("flutter");

    if let Some(path) = new_path
        && (path.trim().is_empty()
            || path.contains(['\n', '\r'])
            || std::path::Path::new(path).is_absolute()
            || std::path::Path::new(path)
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir)))
        {
            return Err("Choose a project-relative asset path without parent-directory segments.".into());
        }
    if old_path == new_path {
        return Ok(source.to_string());
    }

    if flutter_value.is_none() {
        if old_path.is_some() {
            return Err("The asset is not declared in pubspec.yaml.".into());
        }
        let path = new_path.ok_or("A new asset path is required")?;
        let additions = vec![
            "flutter:".to_string(),
            "  assets:".to_string(),
            format!("    - {}", yaml_string(path)),
        ];
        let updated = append_lines(source, &additions);
        serde_yaml::from_str::<serde_yaml::Value>(&updated)
            .map_err(|error| error.to_string())?;
        return Ok(updated);
    }

    let flutter_value = flutter_value.unwrap();
    if !flutter_value.is_mapping() {
        return Err(
            "Convert flutter to a YAML block mapping before importing.".into()
        );
    }
    let Some(flutter_line) = lines.iter().position(|line| {
        let text = manifest_line_text(source, *line);
        is_mapping_key(text, 0, "flutter")
    }) else {
        return Err(
            "Could not safely locate the flutter mapping in pubspec.yaml.".into(),
        );
    };
    let flutter_indent =
        line_indent(manifest_line_text(source, lines[flutter_line]));
    if mapping_value(
        manifest_line_text(source, lines[flutter_line]),
        flutter_indent,
        "flutter",
    )
    .is_some_and(|value| !value.is_empty() && !value.starts_with('#'))
    {
        return Err(
            "Convert flutter to a YAML block mapping before importing.".into()
        );
    }
    let flutter_end = mapping_end(source, &lines, flutter_line, flutter_indent);
    let child_indent = (flutter_line + 1..flutter_end)
        .map(|index| manifest_line_text(source, lines[index]))
        .filter(|text| {
            let trimmed = text.trim_start();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .map(line_indent)
        .filter(|indent| *indent > flutter_indent)
        .min()
        .unwrap_or(flutter_indent + 2);

    let assets_value = flutter_value.get("assets");
    let assets_line = (flutter_line + 1..flutter_end).find(|index| {
        let text = manifest_line_text(source, lines[*index]);
        is_mapping_key(text, child_indent, "assets")
    });
    if assets_value.is_some() && assets_line.is_none() {
        return Err(
            "The flutter.assets entry is not a supported block-style mapping."
                .into(),
        );
    }
    if let Some(value) = assets_value
        && !value.is_null()
        && !value.is_sequence()
    {
        return Err(
            "Convert flutter.assets to a YAML block list before editing it.".into(),
        );
    }

    if let Some(assets_line) = assets_line {
        let assets_indent =
            line_indent(manifest_line_text(source, lines[assets_line]));
        let value_text = mapping_value(
            manifest_line_text(source, lines[assets_line]),
            assets_indent,
            "assets",
        )
        .unwrap_or_default();
        if !value_text.is_empty() && !value_text.starts_with('#') {
            return Err(
                "Convert flutter.assets to a YAML block list before editing it."
                    .into(),
            );
        }
        let assets_end = mapping_end(source, &lines, assets_line, assets_indent);
        let item_indent = (assets_line + 1..assets_end)
            .filter_map(|index| {
                let text = manifest_line_text(source, lines[index]);
                let indent = line_indent(text);
                (indent > assets_indent && text[indent..].starts_with('-'))
                    .then_some(indent)
            })
            .min();
        let entries = item_indent
            .map(|indent| {
                (assets_line + 1..assets_end)
                    .filter(|index| {
                        let text = manifest_line_text(source, lines[*index]);
                        line_indent(text) == indent
                            && text[indent..].starts_with('-')
                    })
                    .filter_map(|index| {
                        asset_entry(source, lines[index], indent)
                            .map(|(value, start, end)| (index, value, start, end))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        if let Some(new_path) = new_path
            && entries.iter().any(|(_, value, _, _)| value == new_path)
        {
            if old_path.is_none() {
                return Ok(source.to_string());
            }
            return Err(
                "The new asset path is already declared in pubspec.yaml.".into()
            );
        }

        if let Some(old_path) = old_path {
            let Some((index, _, scalar_start, scalar_end)) =
                entries.iter().find(|(_, value, _, _)| value == old_path)
            else {
                return Err("The asset is not declared in pubspec.yaml.".into());
            };
            let line = lines[*index];
            if let Some(new_path) = new_path {
                let mut updated =
                    String::with_capacity(source.len() + new_path.len());
                let old_scalar =
                    &source[line.start + scalar_start..line.start + scalar_end];
                let new_scalar = if old_scalar.starts_with('"') {
                    serde_json::to_string(new_path).map_err(|err| err.to_string())?
                } else if !old_scalar.starts_with('\'')
                    && serde_yaml::from_str::<Vec<String>>(&format!(
                        "- {new_path}\n"
                    ))
                    .is_ok_and(|values| values == [new_path])
                {
                    new_path.to_owned()
                } else {
                    yaml_string(new_path)
                };
                updated.push_str(&source[..line.start + scalar_start]);
                updated.push_str(&new_scalar);
                updated.push_str(&source[line.start + scalar_end..]);
                serde_yaml::from_str::<serde_yaml::Value>(&updated)
                    .map_err(|error| error.to_string())?;
                return Ok(updated);
            }
            let text = manifest_line_text(source, line);
            let suffix = &text[*scalar_end..];
            if let Some(comment) = suffix.find('#')
                && suffix[..comment].trim().is_empty()
            {
                let replacement = format!(
                    "{}{}",
                    &text[..line_indent(text)],
                    suffix[comment..].trim_start()
                );
                let mut updated = String::with_capacity(source.len());
                updated.push_str(&source[..line.start]);
                updated.push_str(&replacement);
                updated.push_str(&source[line.content_end..]);
                serde_yaml::from_str::<serde_yaml::Value>(&updated)
                    .map_err(|error| error.to_string())?;
                return Ok(updated);
            }
            let mut updated = String::with_capacity(source.len());
            updated.push_str(&source[..line.start]);
            updated.push_str(&source[line.end..]);
            serde_yaml::from_str::<serde_yaml::Value>(&updated)
                .map_err(|error| error.to_string())?;
            return Ok(updated);
        }

        let path = new_path.ok_or("A new asset path is required")?;
        let list_indent = item_indent.unwrap_or(assets_indent + 2);
        let entry = format!("{}- {}", " ".repeat(list_indent), yaml_string(path));
        let insert_after = entries
            .last()
            .map(|(index, _, _, _)| *index)
            .or_else(|| {
                (assets_line + 1..assets_end).find(|index| {
                    let text = manifest_line_text(source, lines[*index]);
                    let trimmed = text.trim_start();
                    !trimmed.is_empty()
                        && !trimmed.starts_with('#')
                        && line_indent(text) > assets_indent
                })
            })
            .unwrap_or(assets_line);
        let updated = insert_after_line(source, lines[insert_after], &entry);
        serde_yaml::from_str::<serde_yaml::Value>(&updated)
            .map_err(|error| error.to_string())?;
        return Ok(updated);
    }

    if old_path.is_some() {
        return Err("The asset is not declared in pubspec.yaml.".into());
    }
    let path = new_path.ok_or("A new asset path is required")?;
    let block = format!(
        "{}assets:{}{}- {}{}",
        " ".repeat(child_indent),
        manifest_newline(source),
        " ".repeat(child_indent + 2),
        yaml_string(path),
        manifest_newline(source)
    );
    let updated = if flutter_end < lines.len() {
        insert_before_line(source, lines[flutter_end], &block)
    } else {
        let additions = vec![
            format!("{}assets:", " ".repeat(child_indent)),
            format!("{}- {}", " ".repeat(child_indent + 2), yaml_string(path)),
        ];
        append_lines(source, &additions)
    };
    serde_yaml::from_str::<serde_yaml::Value>(&updated)
        .map_err(|error| error.to_string())?;
    Ok(updated)
}

fn register_asset(source: &str, path: &str) -> Result<String, String> {
    edit_pubspec_asset(source, None, Some(path))
}

fn sequence_mapping_value(
    source: &str,
    line: ManifestLine,
    indent: usize,
    key: &str,
) -> Option<String> {
    let text = manifest_line_text(source, line);
    let rest = text.get(indent..)?.strip_prefix('-')?.trim_start();
    let (entry_key, value) = rest.split_once(':')?;
    if entry_key.trim() != key {
        return None;
    }
    serde_yaml::from_str::<serde_yaml::Value>(value.trim())
        .ok()?
        .as_str()
        .map(str::to_string)
}

fn sequence_entry_end(
    source: &str,
    lines: &[ManifestLine],
    start: usize,
    end: usize,
    indent: usize,
) -> usize {
    (start + 1..end)
        .find(|index| {
            let text = manifest_line_text(source, lines[*index]);
            line_indent(text) == indent && text[indent..].starts_with('-')
        })
        .unwrap_or(end)
}

fn register_font(
    source: &str,
    family: &str,
    path: &str,
    weight: u16,
    style: &str,
) -> Result<String, String> {
    let family = family.trim();
    if family.is_empty() || family.contains(['\n', '\r']) {
        return Err("Enter a font family name on one line.".into());
    }
    if !(100..=900).contains(&weight) || !weight.is_multiple_of(100) {
        return Err("Font weight must be one of 100, 200, …, 900.".into());
    }
    if !matches!(style, "normal" | "italic") {
        return Err("Font style must be normal or italic.".into());
    }
    let path_buf = Path::new(path);
    if path.trim().is_empty()
        || path.contains(['\n', '\r'])
        || path_buf.is_absolute()
        || path_buf
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err("Choose a project-relative font asset path.".into());
    }

    let document: serde_yaml::Value =
        serde_yaml::from_str(source).map_err(|error| error.to_string())?;
    let lines = manifest_lines(source);
    let flutter = document.get("flutter");
    if flutter.is_some_and(|value| !value.is_mapping()) {
        return Err(
            "Convert flutter to a YAML block mapping before registering a font."
                .into(),
        );
    }
    let newline = manifest_newline(source);

    let font_lines =
        |family_indent: usize, list_indent: usize, file_indent: usize| {
            vec![
                format!(
                    "{}- family: {}",
                    " ".repeat(family_indent),
                    yaml_string(family)
                ),
                format!("{}fonts:", " ".repeat(family_indent + 2)),
                format!("{}- asset: {}", " ".repeat(list_indent), yaml_string(path)),
                format!("{}weight: {weight}", " ".repeat(file_indent)),
                format!("{}style: {style}", " ".repeat(file_indent)),
            ]
        };

    let Some(flutter) = flutter else {
        let additions = font_lines(4, 8, 10);
        let additions = [
            vec!["flutter:".to_string(), "  fonts:".to_string()],
            additions,
        ]
        .concat();
        let updated = append_lines(source, &additions);
        serde_yaml::from_str::<serde_yaml::Value>(&updated)
            .map_err(|error| error.to_string())?;
        return Ok(updated);
    };

    let flutter_line = lines
        .iter()
        .position(|line| {
            is_mapping_key(manifest_line_text(source, *line), 0, "flutter")
        })
        .ok_or("Could not safely locate the flutter mapping in pubspec.yaml.")?;
    let flutter_indent =
        line_indent(manifest_line_text(source, lines[flutter_line]));
    if mapping_value(
        manifest_line_text(source, lines[flutter_line]),
        flutter_indent,
        "flutter",
    )
    .is_some_and(|value| !value.is_empty() && !value.starts_with('#'))
    {
        return Err(
            "Convert flutter to a YAML block mapping before registering a font."
                .into(),
        );
    }
    let flutter_end = mapping_end(source, &lines, flutter_line, flutter_indent);
    let child_indent = (flutter_line + 1..flutter_end)
        .map(|index| manifest_line_text(source, lines[index]))
        .filter(|text| {
            let trimmed = text.trim_start();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .map(line_indent)
        .filter(|indent| *indent > flutter_indent)
        .min()
        .unwrap_or(flutter_indent + 2);
    let font_value = flutter.get("fonts");
    let fonts_line = (flutter_line + 1..flutter_end).find(|index| {
        is_mapping_key(
            manifest_line_text(source, lines[*index]),
            child_indent,
            "fonts",
        )
    });
    if font_value.is_some() && fonts_line.is_none() {
        return Err(
            "The flutter.fonts entry is not a supported block-style mapping.".into(),
        );
    }
    if font_value.is_some_and(|value| !value.is_null() && !value.is_sequence()) {
        return Err(
            "Convert flutter.fonts to a YAML block list before editing it.".into(),
        );
    }

    let Some(fonts_line) = fonts_line else {
        let mut additions = vec![format!("{}fonts:", " ".repeat(child_indent))];
        additions.extend(font_lines(
            child_indent + 2,
            child_indent + 6,
            child_indent + 8,
        ));
        let block = format!("{}{}", additions.join(newline), newline);
        let updated = if flutter_end < lines.len() {
            insert_before_line(source, lines[flutter_end], &block)
        } else {
            append_lines(source, &additions)
        };
        serde_yaml::from_str::<serde_yaml::Value>(&updated)
            .map_err(|error| error.to_string())?;
        return Ok(updated);
    };

    let fonts_indent = line_indent(manifest_line_text(source, lines[fonts_line]));
    let fonts_value_text = mapping_value(
        manifest_line_text(source, lines[fonts_line]),
        fonts_indent,
        "fonts",
    )
    .unwrap_or_default();
    if !fonts_value_text.is_empty() && !fonts_value_text.starts_with('#') {
        return Err(
            "Convert flutter.fonts to a YAML block list before editing it.".into(),
        );
    }
    let fonts_end = mapping_end(source, &lines, fonts_line, fonts_indent);
    let item_indent = (fonts_line + 1..fonts_end)
        .filter_map(|index| {
            let text = manifest_line_text(source, lines[index]);
            let indent = line_indent(text);
            (indent > fonts_indent && text[indent..].starts_with('-'))
                .then_some(indent)
        })
        .min()
        .unwrap_or(fonts_indent + 2);
    let font_items = font_value
        .and_then(serde_yaml::Value::as_sequence)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let item_indices = (fonts_line + 1..fonts_end)
        .filter(|index| {
            let text = manifest_line_text(source, lines[*index]);
            line_indent(text) == item_indent && text[item_indent..].starts_with('-')
        })
        .collect::<Vec<_>>();
    let matching_items = font_items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            (item.get("family").and_then(serde_yaml::Value::as_str) == Some(family))
                .then_some(index)
        })
        .collect::<Vec<_>>();
    let matching_lines = item_indices
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            (sequence_mapping_value(source, lines[*line], item_indent, "family")
                .as_deref()
                == Some(family))
            .then_some(index)
        })
        .collect::<Vec<_>>();
    if matching_items.len() > 1 || matching_lines.len() > 1 {
        return Err(format!(
            "Font family {family:?} is declared more than once; edit pubspec.yaml manually."
        ));
    }
    if matching_items.len() != matching_lines.len() {
        return Err("The existing font family uses a YAML layout Sparrow cannot safely edit.".into());
    }
    let existing_font = font_items.iter().find_map(|item| {
        item.get("fonts")
            .and_then(serde_yaml::Value::as_sequence)
            .and_then(|fonts| {
                fonts.iter().find(|font| {
                    font.get("asset").and_then(serde_yaml::Value::as_str)
                        == Some(path)
                })
            })
            .map(|font| (item, font))
    });
    let existing_font_count = font_items
        .iter()
        .filter_map(|item| {
            item.get("fonts").and_then(serde_yaml::Value::as_sequence)
        })
        .flatten()
        .filter(|font| {
            font.get("asset").and_then(serde_yaml::Value::as_str) == Some(path)
        })
        .count();
    if existing_font_count > 1 {
        return Err(format!(
            "Font asset {path:?} is already registered more than once; edit pubspec.yaml manually."
        ));
    }
    if let Some((existing_family, existing_font)) = existing_font {
        let existing_weight = existing_font
            .get("weight")
            .and_then(serde_yaml::Value::as_u64)
            .unwrap_or(400);
        let existing_style = existing_font
            .get("style")
            .and_then(serde_yaml::Value::as_str)
            .unwrap_or("normal");
        if existing_family
            .get("family")
            .and_then(serde_yaml::Value::as_str)
            == Some(family)
            && existing_weight == u64::from(weight)
            && existing_style == style
        {
            return Ok(source.to_string());
        }
        return Err(format!(
            "Font asset {path:?} is already registered with different family, weight, or style metadata."
        ));
    }

    if let Some(family_index) = matching_items.first().copied()
        && let Some(existing_fonts) = font_items[family_index]
            .get("fonts")
            .and_then(serde_yaml::Value::as_sequence)
        && existing_fonts.iter().any(|font| {
            font.get("weight")
                .and_then(serde_yaml::Value::as_u64)
                .unwrap_or(400)
                == u64::from(weight)
                && font
                    .get("style")
                    .and_then(serde_yaml::Value::as_str)
                    .unwrap_or("normal")
                    == style
        }) {
            return Err(format!(
                "Font family {family:?} already has a {weight} {style} font; choose different metadata."
            ));
        }

    if let Some(family_index) = matching_items.first().copied() {
        let family_item = &font_items[family_index];
        let family_line_index = *item_indices.get(family_index).ok_or(
            "Could not safely locate the existing font family in pubspec.yaml.",
        )?;
        let family_end = sequence_entry_end(
            source,
            &lines,
            family_line_index,
            fonts_end,
            item_indent,
        );
        let family_indent = (family_line_index + 1..family_end)
            .map(|index| manifest_line_text(source, lines[index]))
            .filter(|text| {
                let trimmed = text.trim_start();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            })
            .map(line_indent)
            .filter(|indent| *indent > item_indent)
            .min()
            .unwrap_or(item_indent + 2);
        let family_fonts_line = (family_line_index + 1..family_end).find(|index| {
            is_mapping_key(
                manifest_line_text(source, lines[*index]),
                family_indent,
                "fonts",
            )
        });
        if family_item.get("fonts").is_some() && family_fonts_line.is_none() {
            return Err(
                "The existing font family uses an unsupported fonts layout.".into(),
            );
        }
        let new_lines = if let Some(family_fonts_line) = family_fonts_line {
            let value = family_item.get("fonts");
            if value.is_some_and(|value| !value.is_null() && !value.is_sequence()) {
                return Err("Convert the selected font family's fonts entry to a YAML block list before editing it.".into());
            }
            let fonts_indent =
                line_indent(manifest_line_text(source, lines[family_fonts_line]));
            let value_text = mapping_value(
                manifest_line_text(source, lines[family_fonts_line]),
                fonts_indent,
                "fonts",
            )
            .unwrap_or_default();
            if !value_text.is_empty() && !value_text.starts_with('#') {
                return Err("Convert the selected font family's fonts entry to a YAML block list before editing it.".into());
            }
            let nested_end =
                mapping_end(source, &lines, family_fonts_line, fonts_indent);
            let nested_item_indent = (family_fonts_line + 1..nested_end)
                .filter_map(|index| {
                    let text = manifest_line_text(source, lines[index]);
                    let indent = line_indent(text);
                    (indent > fonts_indent && text[indent..].starts_with('-'))
                        .then_some(indent)
                })
                .min()
                .unwrap_or(fonts_indent + 2);
            let asset_indent = nested_item_indent + 2;
            let lines_to_insert = vec![
                format!(
                    "{}- asset: {}",
                    " ".repeat(nested_item_indent),
                    yaml_string(path)
                ),
                format!("{}weight: {weight}", " ".repeat(asset_indent)),
                format!("{}style: {style}", " ".repeat(asset_indent)),
            ];
            (lines_to_insert, nested_end)
        } else {
            let asset_indent = family_indent + 4;
            let lines_to_insert = vec![
                format!("{}fonts:", " ".repeat(family_indent)),
                format!(
                    "{}- asset: {}",
                    " ".repeat(family_indent + 2),
                    yaml_string(path)
                ),
                format!("{}weight: {weight}", " ".repeat(asset_indent)),
                format!("{}style: {style}", " ".repeat(asset_indent)),
            ];
            (lines_to_insert, family_end)
        };
        let block = format!("{}{}", new_lines.0.join(newline), newline);
        let updated = if new_lines.1 < lines.len() {
            insert_before_line(source, lines[new_lines.1], &block)
        } else {
            append_lines(source, &new_lines.0)
        };
        serde_yaml::from_str::<serde_yaml::Value>(&updated)
            .map_err(|error| error.to_string())?;
        return Ok(updated);
    }

    let additions = font_lines(item_indent, item_indent + 4, item_indent + 6);
    let block = format!("{}{}", additions.join(newline), newline);
    let updated = if let Some(last_item) = item_indices.last().copied() {
        let end =
            sequence_entry_end(source, &lines, last_item, fonts_end, item_indent);
        if end < lines.len() {
            insert_before_line(source, lines[end], &block)
        } else {
            append_lines(source, &additions)
        }
    } else if fonts_end < lines.len() {
        insert_before_line(source, lines[fonts_end], &block)
    } else {
        append_lines(source, &additions)
    };
    serde_yaml::from_str::<serde_yaml::Value>(&updated)
        .map_err(|error| error.to_string())?;
    Ok(updated)
}

fn manifest_diff(before: &str, after: &str) -> String {
    let before = before.lines().collect::<Vec<_>>();
    let after = after.lines().collect::<Vec<_>>();
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(left, right)| left == right)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let mut diff = String::new();
    for line in &before[prefix..before.len() - suffix] {
        diff.push_str("− ");
        diff.push_str(line);
        diff.push('\n');
    }
    for line in &after[prefix..after.len() - suffix] {
        diff.push_str("+ ");
        diff.push_str(line);
        diff.push('\n');
    }
    if diff.is_empty() {
        "No pubspec.yaml changes are needed.".into()
    } else {
        format!("pubspec.yaml changes:\n{diff}")
    }
}

fn resolve_import_destination(
    source: &Path,
    destination: &Path,
) -> Result<PathBuf, String> {
    let destination_text = destination.to_string_lossy();
    if destination_text.ends_with(std::path::MAIN_SEPARATOR) || destination.is_dir()
    {
        let filename = source
            .file_name()
            .ok_or("The selected source file has no filename")?;
        Ok(destination.join(filename))
    } else {
        Ok(destination.to_path_buf())
    }
}

fn keep_both_destination(
    root: &Path,
    destination: &Path,
    planned_destinations: &HashSet<PathBuf>,
) -> Result<PathBuf, String> {
    let stem = destination
        .file_stem()
        .ok_or("The destination file has no name")?;
    let extension = destination.extension();
    for suffix in 2_u64.. {
        let mut filename = stem.to_os_string();
        filename.push(format!("_{suffix}"));
        if let Some(extension) = extension {
            filename.push(".");
            filename.push(extension);
        }
        let candidate = destination.with_file_name(filename);
        if !root.join(&candidate).exists()
            && !planned_destinations.contains(&candidate)
        {
            return Ok(candidate);
        }
    }
    Err("Could not find an unused destination filename.".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AssetImportConflictPolicy {
    Skip,
    Replace,
    KeepBoth,
}

impl std::fmt::Display for AssetImportConflictPolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Skip => "Skip",
            Self::Replace => "Replace",
            Self::KeepBoth => "Keep both",
        })
    }
}

#[derive(Clone)]
struct AssetImportEntry {
    source: PathBuf,
    source_snapshot: Option<Vec<u8>>,
    destination: PathBuf,
    before: Option<Vec<u8>>,
    skipped: bool,
}

const ASSET_IMPORT_UNDO_METADATA: &str =
    ".sparrow/resource-manager/import-undo.json";
const ASSET_IMPORT_BACKUPS: &str = ".sparrow/resource-manager/import-backups";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct AssetImportUndoRecord {
    backup_id: String,
    files: Vec<project_changes::BackupEntry>,
    created_directories: Vec<String>,
    reverted: bool,
    pubspec_changed: bool,
}

#[derive(Clone)]
pub(super) struct AssetImportUndo {
    root: PathBuf,
    metadata_relative: PathBuf,
    backup_directory: PathBuf,
    backup_id: String,
    record: AssetImportUndoRecord,
}

// The asset tools share one last-change record per project. Serialize its
// on-disk updates within this Sparrow process.
static ASSET_CHANGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl AssetImportUndo {
    pub(super) fn changes_pubspec(&self) -> bool {
        self.record.pubspec_changed
    }

    pub(super) fn revert(self) -> Result<(), String> {
        let _guard = ASSET_CHANGE_LOCK
            .lock()
            .map_err(|_| "The asset transaction lock is unavailable.")?;
        if self.record.reverted {
            return Err("This asset import has already been undone.".into());
        }
        if self.record.backup_id != self.backup_id {
            return Err("The asset import backup record is inconsistent.".into());
        }
        let expected = serde_json::to_vec_pretty(&self.record)
            .map_err(|error| error.to_string())?;
        let metadata_path = self.root.join(&self.metadata_relative);
        if std::fs::read(&metadata_path).ok().as_deref() != Some(expected.as_slice())
        {
            return Err(
                "A newer asset import replaced this undo record; refusing to revert it."
                    .into(),
            );
        }
        let mut updated_record = self.record.clone();
        updated_record.reverted = true;
        let updated_metadata = serde_json::to_vec_pretty(&updated_record)
            .map_err(|error| error.to_string())?;
        project_changes::revert_project_changes(
            project_changes::ProjectChangeRestore {
                root: &self.root,
                metadata_relative: &self.metadata_relative,
                backup_directory: &self.backup_directory,
                backup_id: &self.backup_id,
                entries: &self.record.files,
                created_directories: &self.record.created_directories,
                updated_metadata: &updated_metadata,
                label: "asset change",
            },
        )?;
        if let Err(error) = project_changes::remove_project_backup_directory(
            &self.root,
            &self.backup_directory,
            &self.backup_id,
            &self.record.files,
            "asset change",
        ) {
            tracing::warn!(%error, "Could not clean up the reverted asset-change backup");
        }
        Ok(())
    }
}

fn asset_import_backup_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{}-{timestamp}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn apply_asset_project_changes(
    root: &Path,
    backup_id: String,
    changes: &[project_changes::ProjectFileChange],
    pubspec_changed: bool,
    validate: impl FnOnce() -> Result<(), String>,
) -> Result<AssetImportUndo, String> {
    let _guard = ASSET_CHANGE_LOCK
        .lock()
        .map_err(|_| "The asset transaction lock is unavailable.")?;
    validate()?;
    let metadata_relative = PathBuf::from(ASSET_IMPORT_UNDO_METADATA);
    let backup_directory = PathBuf::from(ASSET_IMPORT_BACKUPS);
    let previous_record =
        project_changes::safe_project_path(root, &metadata_relative)
            .and_then(|path| project_changes::read_regular_file_or_missing(&path))
            .ok()
            .flatten()
            .and_then(|bytes| {
                serde_json::from_slice::<AssetImportUndoRecord>(&bytes).ok()
            })
            .filter(|record| record.backup_id != backup_id);
    let record_backup_id = backup_id.clone();
    project_changes::apply_project_changes(
        root,
        &metadata_relative,
        &backup_directory,
        &backup_id,
        changes,
        "asset change",
        move |files, created_directories| {
            Ok(AssetImportUndoRecord {
                backup_id: record_backup_id,
                files,
                created_directories,
                reverted: false,
                pubspec_changed,
            })
        },
    )?;
    let metadata =
        std::fs::read(root.join(&metadata_relative)).map_err(|error| {
            format!("Could not read the asset change undo record: {error}")
        })?;
    let record: AssetImportUndoRecord =
        serde_json::from_slice(&metadata).map_err(|error| {
            format!("Could not read the asset change undo record: {error}")
        })?;
    if let Some(previous) = previous_record
        && let Err(error) = project_changes::remove_project_backup_directory(
            root,
            &backup_directory,
            &previous.backup_id,
            &previous.files,
            "asset change",
        )
    {
        tracing::warn!(
            backup_id = %previous.backup_id,
            %error,
            "Could not clean up the superseded asset-change backup"
        );
    }
    Ok(AssetImportUndo {
        root: root.to_path_buf(),
        metadata_relative,
        backup_directory,
        backup_id,
        record,
    })
}

#[derive(Clone)]
pub(super) struct AssetImportPlan {
    root: PathBuf,
    duplicate_group: Option<(AssetGroup, PathBuf)>,
    entries: Vec<AssetImportEntry>,
    pubspec_change: Option<(String, String)>,
    backup_id: String,
    details: String,
}

impl AssetImportPlan {
    pub(super) fn details(&self) -> &str {
        &self.details
    }

    pub(super) fn changes_pubspec(&self) -> bool {
        self.pubspec_change
            .as_ref()
            .is_some_and(|(original, updated)| original != updated)
    }

    fn apply(&self) -> Result<Option<AssetImportUndo>, String> {
        let pubspec = self.root.join("pubspec.yaml");
        if let Some((original, _)) = &self.pubspec_change
            && std::fs::read_to_string(&pubspec).ok().as_deref()
                != Some(original.as_str())
        {
            return Err(
                "pubspec.yaml changed after preview. Review the current manifest and retry."
                    .into(),
            );
        }
        let imports = self
            .entries
            .iter()
            .filter(|entry| !entry.skipped)
            .collect::<Vec<_>>();
        if imports.is_empty() {
            return Ok(None);
        }
        let mut changes = Vec::with_capacity(
            imports.len() + usize::from(self.pubspec_change.is_some()),
        );
        for entry in &imports {
            if !entry.source.is_file() {
                return Err(format!(
                    "The source file no longer exists: {}",
                    entry.source.display()
                ));
            }
            let after = if let Some(snapshot) = &entry.source_snapshot {
                let current = std::fs::read(&entry.source).map_err(|error| {
                    format!("{}: {error}", entry.source.display())
                })?;
                if &current != snapshot {
                    return Err(format!(
                        "The replacement source changed after preview: {}",
                        entry.source.display()
                    ));
                }
                snapshot.clone()
            } else {
                std::fs::read(&entry.source).map_err(|error| {
                    format!("{}: {error}", entry.source.display())
                })?
            };
            changes.push(project_changes::ProjectFileChange {
                relative_path: entry.destination.clone(),
                before: entry.before.clone(),
                after,
                delete: false,
            });
        }

        if let Some((original, updated)) = &self.pubspec_change {
            changes.push(project_changes::ProjectFileChange {
                relative_path: PathBuf::from("pubspec.yaml"),
                before: Some(original.as_bytes().to_vec()),
                after: updated.as_bytes().to_vec(),
                delete: false,
            });
        }

        apply_asset_project_changes(
            &self.root,
            self.backup_id.clone(),
            &changes,
            self.changes_pubspec(),
            || {
                if let Some((group, destination)) = &self.duplicate_group {
                    group.verify(&self.root)?;
                    if !group_files(&self.root, destination)?.is_empty() {
                        return Err("The destination resolution group changed. Preview again.".into());
                    }
                }
                Ok(())
            },
        )
        .map(Some)
    }
}

#[derive(Clone)]
pub(super) struct AssetDeletePlan {
    root: PathBuf,
    group: AssetGroup,
    files: Vec<project_changes::ProjectFileChange>,
    manifest_before: String,
    pubspec_change: Option<String>,
    manifest_entry_available: bool,
    backup_id: String,
    details: String,
}

impl AssetDeletePlan {
    pub(super) fn details(&self) -> &str {
        &self.details
    }

    pub(super) fn has_manifest_entry(&self) -> bool {
        self.manifest_entry_available
    }

    pub(super) fn changes_pubspec(&self) -> bool {
        self.pubspec_change.is_some()
    }

    pub(super) fn file_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.group.files.iter().map(|path| self.root.join(path))
    }

    pub(super) fn apply(&self) -> Result<AssetImportUndo, String> {
        let mut changes = self.files.clone();
        if let Some(updated) = &self.pubspec_change {
            changes.push(project_changes::ProjectFileChange {
                relative_path: PathBuf::from("pubspec.yaml"),
                before: Some(self.manifest_before.as_bytes().to_vec()),
                after: updated.as_bytes().to_vec(),
                delete: false,
            });
        }
        apply_asset_project_changes(
            &self.root,
            self.backup_id.clone(),
            &changes,
            self.changes_pubspec(),
            || {
                self.group.verify(&self.root)?;
                let manifest = project_changes::safe_project_path(
                    &self.root,
                    Path::new("pubspec.yaml"),
                )?;
                if std::fs::read_to_string(manifest).ok().as_deref()
                    != Some(&self.manifest_before)
                {
                    return Err("pubspec.yaml changed after preview. Preview the deletion again.".into());
                }
                Ok(())
            },
        )
    }
}

pub(super) fn preview_asset_delete(
    root: &Path,
    source: &Path,
    remove_manifest_entry: bool,
) -> Result<AssetDeletePlan, String> {
    let (root, group) = AssetGroup::from_source(root, source)?;
    let mut files = Vec::with_capacity(group.files.len());
    for relative in &group.files {
        let target = project_changes::safe_project_path(&root, relative)?;
        let before = project_changes::read_regular_file_or_missing(&target)?
            .ok_or("An asset file no longer exists. Refresh and preview again.")?;
        files.push(project_changes::ProjectFileChange {
            relative_path: relative.clone(),
            before: Some(before),
            after: Vec::new(),
            delete: true,
        });
    }
    let asset_paths = group.logical_paths().map(manifest_path).collect::<Vec<_>>();
    let (reference_count, references) =
        find_dart_asset_references(&root, &asset_paths);
    let pubspec_path =
        project_changes::safe_project_path(&root, Path::new("pubspec.yaml"))?;
    let original_manifest = std::fs::read_to_string(&pubspec_path)
        .map_err(|error| format!("Could not read pubspec.yaml: {error}"))?;
    let mut details = vec![
        format!("Delete {}", group.base.display()),
        "Dart scan checks literal path matches only; files over 1 MiB may be skipped, and at most 8 lines of up to 300 characters are shown.".into(),
    ];
    details.extend(
        group
            .files
            .iter()
            .map(|path| format!("Remove {}", path.display())),
    );
    let updated_manifest = match edit_manifest(
        &original_manifest,
        asset_paths.into_iter().map(|path| (path, None)),
    ) {
        Ok(updated) => updated,
        Err(error) if !remove_manifest_entry => {
            details.push(format!(
                "pubspec.yaml entries require manual review. {error}"
            ));
            None
        }
        Err(error) => return Err(error),
    };
    let manifest_entry_available = updated_manifest.is_some();
    let pubspec_change = if remove_manifest_entry {
        Some(updated_manifest.ok_or_else(|| {
            "No exact file entry can be safely removed from pubspec.yaml; the asset may be covered by a folder declaration.".to_string()
        })?)
    } else {
        None
    };

    if reference_count == 0 {
        details.push(
            "No literal Dart path matches were found in the scanned files; dynamic references may be missed.".into(),
        );
    } else {
        details.push(format!(
            "Warning: found {reference_count} possible literal Dart path match(es) (best effort):"
        ));
        details.extend(references);
    }
    if manifest_entry_available {
        details.push(if remove_manifest_entry {
            "Remove the exact file declaration from pubspec.yaml.".into()
        } else {
            "An exact pubspec.yaml file declaration is available to remove optionally.".into()
        });
    } else {
        details.push(
            "No exact file declaration was found; any folder declaration will be preserved.".into(),
        );
    }
    if let Some(updated) = &pubspec_change {
        details.push(format!(
            "pubspec.yaml diff:\n{}",
            project_changes::text_diff("pubspec.yaml", &original_manifest, updated)
        ));
    }

    Ok(AssetDeletePlan {
        root,
        group,
        files,
        manifest_before: original_manifest,
        pubspec_change,
        manifest_entry_available,
        backup_id: asset_import_backup_id(),
        details: details.join("\n"),
    })
}

fn find_dart_asset_references(
    root: &Path,
    asset_paths: &[String],
) -> (usize, Vec<String>) {
    let mut files = Vec::new();
    walk(root, &mut files, 0);
    let mut count = 0;
    let mut matches = Vec::new();
    for path in files {
        if path.extension().and_then(|extension| extension.to_str()) != Some("dart")
        {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > 1024 * 1024 {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let relative = path.strip_prefix(root).unwrap_or(&path);
        for (line_index, line) in source.lines().enumerate() {
            if asset_paths.iter().any(|path| line.contains(path)) {
                count += 1;
                if matches.len() < 8 {
                    let trimmed = line.trim();
                    let preview_line = if trimmed.chars().count() > 300 {
                        format!("{}…", trimmed.chars().take(299).collect::<String>())
                    } else {
                        trimmed.to_string()
                    };
                    matches.push(format!(
                        "{}:{}: {}",
                        relative.display(),
                        line_index + 1,
                        preview_line
                    ));
                }
            }
        }
    }
    if count > matches.len() {
        matches.push(format!(
            "…and {} more matching line(s).",
            count - matches.len()
        ));
    }
    (count, matches)
}

pub(super) fn preview_asset_import(
    root: &Path,
    source: &Path,
    destination: &Path,
) -> Result<AssetImportPlan, String> {
    let destination = resolve_import_destination(source, destination)?;
    if root.join(&destination).exists() {
        return Err("A file already exists at the destination.".into());
    }
    preview_asset_import_batch(root, &[source.to_path_buf()], &destination)
}

pub(super) fn preview_asset_import_batch(
    root: &Path,
    sources: &[PathBuf],
    destination: &Path,
) -> Result<AssetImportPlan, String> {
    preview_asset_import_batch_with_policy(
        root,
        sources,
        destination,
        AssetImportConflictPolicy::Skip,
    )
}

pub(super) fn preview_asset_import_batch_with_policy(
    root: &Path,
    sources: &[PathBuf],
    destination: &Path,
    conflict_policy: AssetImportConflictPolicy,
) -> Result<AssetImportPlan, String> {
    preview_asset_import_batch_with_registration(
        root,
        sources,
        destination,
        conflict_policy,
        None,
    )
}

pub(super) fn preview_asset_font_import(
    root: &Path,
    sources: &[PathBuf],
    destination: &Path,
    conflict_policy: AssetImportConflictPolicy,
    family: &str,
    weight: u16,
    style: &str,
) -> Result<AssetImportPlan, String> {
    if sources.len() != 1 {
        return Err("Register one font file at a time so each file gets explicit weight and style metadata.".into());
    }
    let supported_font = |path: &Path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension.to_ascii_lowercase().as_str(), "ttf" | "otf")
            })
    };
    if !supported_font(&sources[0]) {
        return Err("Choose a .ttf or .otf font file to register.".into());
    }
    if destination.components().any(|component| {
        matches!(
            component,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return Err("Choose a destination inside the project.".into());
    }
    preview_asset_import_batch_with_registration(
        root,
        sources,
        destination,
        conflict_policy,
        Some(FontImportOptions {
            family: family.to_string(),
            weight,
            style: style.to_string(),
        }),
    )
}

#[derive(Clone)]
struct FontImportOptions {
    family: String,
    weight: u16,
    style: String,
}

fn preview_asset_import_batch_with_registration(
    root: &Path,
    sources: &[PathBuf],
    destination: &Path,
    conflict_policy: AssetImportConflictPolicy,
    font: Option<FontImportOptions>,
) -> Result<AssetImportPlan, String> {
    use std::path::Component;
    if sources.is_empty() {
        return Err("Choose one or more existing local files to import.".into());
    }
    if destination.as_os_str().is_empty()
        || destination.is_absolute()
        || destination.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("Choose a destination inside the project.".into());
    }
    let mut entries = Vec::with_capacity(sources.len());
    let mut planned_destinations = HashSet::new();
    let mut manifest = None::<(String, String)>;
    let mut details = Vec::with_capacity(sources.len());
    let mut copied_count = 0;
    let mut replaced_count = 0;
    let mut skipped_count = 0;
    for source in sources {
        if !source.is_file() {
            return Err(format!(
                "Choose an existing local file to import: {}",
                source.display()
            ));
        }
        let requested_destination = resolve_import_destination(source, destination)?;
        if font.is_some()
            && !matches!(
                requested_destination
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("ttf" | "otf")
            )
        {
            return Err(
                "The destination must keep the font's .ttf or .otf extension."
                    .into(),
            );
        }
        let target =
            project_changes::safe_project_path(root, &requested_destination)?;
        let target_exists = match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.is_file() => true,
            Ok(_) => {
                return Err(format!("{} is not a regular file.", target.display()));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(format!(
                    "Could not inspect {}: {error}",
                    target.display()
                ));
            }
        };
        let duplicate = planned_destinations.contains(&requested_destination);
        let conflict = target_exists || duplicate;
        let (entry_destination, skipped) = match conflict_policy {
            AssetImportConflictPolicy::Skip if conflict => {
                (requested_destination.clone(), true)
            }
            AssetImportConflictPolicy::Replace if duplicate => {
                (requested_destination.clone(), true)
            }
            AssetImportConflictPolicy::KeepBoth if conflict => (
                keep_both_destination(
                    root,
                    &requested_destination,
                    &planned_destinations,
                )?,
                false,
            ),
            _ => (requested_destination.clone(), false),
        };
        let before = if !skipped
            && conflict_policy == AssetImportConflictPolicy::Replace
            && target_exists
        {
            project_changes::read_regular_file_or_missing(&target)?
        } else {
            None
        };
        planned_destinations.insert(entry_destination.clone());
        let android = entry_destination.starts_with("android")
            && entry_destination
                .components()
                .any(|part| part.as_os_str() == "res");
        if font.is_some() && android {
            return Err(
                "Registered fonts must be stored outside Android res/ folders."
                    .into(),
            );
        }
        if android {
            let stem = entry_destination
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if stem.is_empty()
                || !stem.chars().all(|character| {
                    character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || character == '_'
                        || character == '.'
                })
            {
                return Err("Android resource filenames must use lowercase letters, digits and underscores.".into());
            }
        }
        let name = source.file_name().unwrap_or_default().to_string_lossy();
        if skipped {
            skipped_count += 1;
            if duplicate {
                details.push(format!(
                    "Skip {name} → {} (another selected file already targets this path).",
                    entry_destination.display()
                ));
            } else {
                details.push(format!(
                    "Skip {name} → {} (destination already exists).",
                    entry_destination.display()
                ));
            }
        } else {
            if before.is_some() {
                replaced_count += 1;
                details.push(format!(
                    "Replace {name} at {} (the previous file will be backed up for Undo).",
                    entry_destination.display()
                ));
            } else if conflict {
                copied_count += 1;
                details.push(format!(
                    "Keep both {name} → {}",
                    entry_destination.display()
                ));
            } else {
                copied_count += 1;
                details
                    .push(format!("Copy {name} to {}", entry_destination.display()));
            }
            if !android {
                let pubspec = root.join("pubspec.yaml");
                let (original, current) = match &manifest {
                    Some((original, current)) => (original.clone(), current.clone()),
                    None => {
                        let original = std::fs::read_to_string(&pubspec)
                            .map_err(|error| error.to_string())?;
                        (original.clone(), original)
                    }
                };
                let manifest_path =
                    entry_destination.to_string_lossy().replace('\\', "/");
                let updated = if let Some(font) = &font {
                    register_font(
                        &current,
                        &font.family,
                        &manifest_path,
                        font.weight,
                        &font.style,
                    )?
                } else {
                    register_asset(&current, &manifest_path)?
                };
                manifest = Some((original, updated));
            }
        }
        let source_snapshot = if font.is_some() && !skipped {
            Some(std::fs::read(source).map_err(|error| {
                format!(
                    "Could not snapshot font source {}: {error}",
                    source.display()
                )
            })?)
        } else {
            None
        };
        entries.push(AssetImportEntry {
            source: source.clone(),
            source_snapshot,
            destination: entry_destination,
            before,
            skipped,
        });
    }
    let pubspec_change = manifest.filter(|(original, updated)| original != updated);
    let changes = match &pubspec_change {
        Some((original, updated)) => manifest_diff(original, updated),
        None if copied_count > 0
            && entries.iter().all(|entry| {
                entry.destination.starts_with("android")
                    && entry
                        .destination
                        .components()
                        .any(|part| part.as_os_str() == "res")
            }) =>
        {
            "Android resources do not require a pubspec.yaml change.".to_string()
        }
        None => "No pubspec.yaml changes are needed.".into(),
    };
    details.push(format!(
        "{copied_count} file(s) to copy; {replaced_count} to replace; {skipped_count} skipped."
    ));
    if copied_count + replaced_count > 0 {
        details.push(
            "After applying, Undo last import will be available in the Resource Manager."
                .into(),
        );
    }
    details.push(changes);
    Ok(AssetImportPlan {
        root: root.to_path_buf(),
        duplicate_group: None,
        entries,
        pubspec_change,
        backup_id: asset_import_backup_id(),
        details: details.join("\n"),
    })
}

pub(super) fn preview_asset_replace(
    root: &Path,
    source: &Path,
    target: &Path,
) -> Result<AssetImportPlan, String> {
    let relative_target = target.strip_prefix(root).map_err(|_| {
        "The asset to replace must be inside the open project.".to_string()
    })?;
    if relative_target
        .components()
        .next()
        .and_then(|component| component.as_os_str().to_str())
        != Some("assets")
        || relative_target.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err("Only a project asset under assets/ can be replaced.".into());
    }
    if !source.is_file() {
        return Err(
            "Choose an existing local file as the replacement source.".into()
        );
    }
    if source == target
        || source
            .canonicalize()
            .ok()
            .zip(target.canonicalize().ok())
            .is_some_and(|(source, target)| source == target)
    {
        return Err("Choose a different file to replace this asset.".into());
    }
    let source_extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let target_extension = target
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if source_extension != target_extension {
        return Err(
            "Choose a replacement file with the same extension to preserve the asset type."
                .into(),
        );
    }
    let target_path = project_changes::safe_project_path(root, relative_target)?;
    let before = project_changes::read_regular_file_or_missing(&target_path)?
        .ok_or_else(|| "The selected asset no longer exists.".to_string())?;
    let source_snapshot = std::fs::read(source)
        .map_err(|error| format!("Could not read replacement source: {error}"))?;
    let mut details = vec![format!(
        "Replace {} with {} ({} bytes → {} bytes). The destination path and pubspec.yaml declaration stay unchanged.",
        relative_target.display(),
        source.display(),
        before.len(),
        source_snapshot.len()
    )];
    details.push(
        "The existing asset will be backed up for Undo; the selected source is snapshotted and rechecked before Apply."
            .into(),
    );
    Ok(AssetImportPlan {
        root: root.to_path_buf(),
        duplicate_group: None,
        entries: vec![AssetImportEntry {
            source: source.to_path_buf(),
            source_snapshot: Some(source_snapshot),
            destination: relative_target.to_path_buf(),
            before: Some(before),
            skipped: false,
        }],
        pubspec_change: None,
        backup_id: asset_import_backup_id(),
        details: details.join("\n"),
    })
}

pub(super) fn preview_asset_group_duplicate(
    root: &Path,
    variants: &[Variant],
    destination: &Path,
) -> Result<AssetImportPlan, String> {
    use std::path::Component;

    let source = variants.first().ok_or("Choose an asset to duplicate.")?;
    if destination.is_absolute()
        || destination.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
        || destination
            .components()
            .next()
            .and_then(|component| component.as_os_str().to_str())
            != Some("assets")
    {
        return Err(
            "Choose a destination inside the project's assets/ directory.".into(),
        );
    }
    let (root, group) = AssetGroup::from_source(root, &source.path)?;
    for variant in variants {
        let absolute = variant.path.canonicalize().map_err(
            |_| "The selected asset group changed. Refresh and preview again.",
        )?;
        if !absolute
            .strip_prefix(&root)
            .is_ok_and(|path| group.files.iter().any(|file| file == path))
        {
            return Err(
                "The selected files do not belong to one resolution group.".into()
            );
        }
    }
    let base_parent = group
        .base
        .parent()
        .ok_or("The base asset has no parent directory.")?;
    let stem = group
        .base
        .file_stem()
        .ok_or("The base asset has no filename stem.")?;
    let extension = group.base.extension();

    let mut base_target = None;
    for suffix in 2..=10_000 {
        let mut name = stem.to_os_string();
        name.push(format!("_{suffix}"));
        if let Some(extension) = extension {
            name.push(".");
            name.push(extension);
        }
        let candidate = destination.join(name);
        if group_files(&root, &candidate)?.is_empty() {
            base_target = Some(candidate);
            break;
        }
    }
    let base_target = base_target
        .ok_or("No available filename suffix was found for this asset group.")?;
    let pubspec =
        project_changes::safe_project_path(&root, Path::new("pubspec.yaml"))?;
    let original = std::fs::read_to_string(pubspec)
        .map_err(|error| format!("Could not read pubspec.yaml: {error}"))?;
    let manifest_path = base_target.to_string_lossy().replace('\\', "/");
    let updated = register_asset(&original, &manifest_path)?;
    let pubspec_change = (original != updated).then_some((original, updated));
    let mut details = vec![format!(
        "Duplicate {} resolution variants as {}.",
        group.files.len(),
        manifest_path
    )];
    let name = base_target
        .file_name()
        .ok_or("The duplicate has no filename.")?;
    let mut entries = Vec::with_capacity(group.files.len());
    for file in &group.files {
        let relative = file
            .strip_prefix(base_parent)
            .map_err(|_| "A variant is outside the base asset directory.")?;
        let source = project_changes::safe_project_path(&root, file)?;
        let snapshot = project_changes::read_regular_file_or_missing(&source)?
            .ok_or("An asset file no longer exists. Refresh and preview again.")?;
        let target = destination.join(relative.with_file_name(name));
        details.push(format!("Copy {} → {}", file.display(), target.display()));
        entries.push(AssetImportEntry {
            source,
            source_snapshot: Some(snapshot),
            destination: target,
            before: None,
            skipped: false,
        });
    }
    details.push(match &pubspec_change {
        Some((original, updated)) => manifest_diff(original, updated),
        None => "No pubspec.yaml changes are needed.".into(),
    });
    Ok(AssetImportPlan {
        root,
        duplicate_group: Some((group, base_target)),
        entries,
        pubspec_change,
        backup_id: asset_import_backup_id(),
        details: details.join("\n"),
    })
}

pub(super) fn apply_asset_import(plan: AssetImportPlan) -> Result<(), String> {
    plan.apply().map(|_| ())
}

pub(super) fn apply_asset_import_with_undo(
    plan: AssetImportPlan,
) -> Result<Option<AssetImportUndo>, String> {
    plan.apply()
}

pub fn import_asset(
    root: &Path,
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    let plan = preview_asset_import(root, source, destination)?;
    apply_asset_import(plan)
}
pub fn create_value(
    root: &Path,
    module: &str,
    kind: Kind,
    name: &str,
    value: &str,
) -> Result<(), String> {
    if !matches!(kind, Kind::Color | Kind::String) {
        return Err("Choose a color or string resource.".into());
    }
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        || name.starts_with(char::is_numeric)
    {
        return Err("Use a lowercase Android resource name containing letters, digits and underscores.".into());
    }
    let module = if module.starts_with("android/") && !module.contains("..") {
        module
    } else {
        "android/app"
    };
    let tag = if kind == Kind::Color {
        "color"
    } else {
        "string"
    };
    if kind == Kind::Color && color(value).is_none() && !value.starts_with("@color/")
    {
        return Err(
            "Enter an RGB/ARGB hexadecimal color or @color reference.".into()
        );
    }
    let path = root
        .join(module)
        .join("src/main/res/values")
        .join(format!("{tag}s.xml"));
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "<resources>\n</resources>\n".into()
        }
        Err(error) => return Err(error.to_string()),
    };
    let xml = roxmltree::Document::parse(&source).map_err(|e| e.to_string())?;
    if xml.root_element().tag_name().name() != "resources" {
        return Err("The destination is not an Android resources document.".into());
    }
    if xml
        .root_element()
        .children()
        .any(|node| node.attribute("name") == Some(name))
    {
        return Err("A resource with this name already exists.".into());
    }
    let value = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let entry = format!("  <{tag} name=\"{name}\">{value}</{tag}>\n");
    let updated = if let Some(end) = source.rfind("</resources>") {
        format!("{}{}{}", &source[..end], entry, &source[end..])
    } else if let Some(end) = source.rfind("/>") {
        format!("{}>\n{entry}</resources>\n", &source[..end])
    } else {
        return Err("Could not find the resources document root.".into());
    };
    crate::persistence::write_files(vec![(path, updated)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_reads_declared_assets_android_values_and_variants() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        std::fs::create_dir_all(r.join("assets/2.0x")).unwrap();
        std::fs::write(r.join("assets/icon.png"), "image").unwrap();
        std::fs::write(r.join("assets/2.0x/icon.png"), "image").unwrap();
        std::fs::write(
            r.join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n    - assets/\n",
        )
        .unwrap();
        for qualifier in ["values", "values-fr"] {
            let dir = r.join("android/app/src/main/res").join(qualifier);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("strings.xml"),"<resources><string name=\"title\">Hello &amp; world</string><color name=\"accent\">#FFAA00</color></resources>").unwrap();
        }
        let data = scan(r).unwrap();
        assert_eq!(
            data.iter()
                .find(|item| item.kind == Kind::Asset)
                .unwrap()
                .variants
                .len(),
            2
        );
        assert_eq!(
            data.iter()
                .find(|item| item.kind == Kind::String)
                .unwrap()
                .variants
                .len(),
            2
        );
        assert!(color("#FFAA00").is_some());
        assert!(color("@color/accent").is_none());
    }
    #[test]
    fn inventory_stamp_changes_when_asset_contents_change() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path();
        std::fs::create_dir_all(project.join("assets")).unwrap();
        let asset_path = project.join("assets/icon.png");
        std::fs::write(&asset_path, "before").unwrap();
        std::fs::write(
            project.join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n",
        )
        .unwrap();

        let stamp = || {
            scan(project)
                .unwrap()
                .into_iter()
                .find(|resource| resource.kind == Kind::Asset)
                .unwrap()
                .variants
                .into_iter()
                .find(|variant| variant.path == asset_path)
                .unwrap()
                .stamp
                .unwrap()
        };
        let before = stamp();
        std::fs::write(&asset_path, "updated-content").unwrap();
        let after = stamp();

        assert_ne!(before, after);
        assert_eq!(after.1, "updated-content".len() as u64);
    }
    #[test]
    fn inventory_includes_resolution_variants_for_a_declared_file() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        for scale in ["1.5x", "2.0x", "3.0x"] {
            let directory = r.join("assets").join(scale);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("icon.png"), "variant").unwrap();
        }
        std::fs::create_dir_all(r.join("assets/2.0x")).unwrap();
        std::fs::write(r.join("assets/icon.png"), "base").unwrap();
        std::fs::write(r.join("assets/2.0x/other.png"), "other").unwrap();
        std::fs::write(
            r.join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n",
        )
        .unwrap();
        let inventory = scan(r).unwrap();
        assert_eq!(inventory.len(), 1);
        let asset = &inventory[0];
        assert_eq!(asset.name, "assets/icon.png");
        let variants = asset
            .variants
            .iter()
            .map(|variant| {
                (
                    variant
                        .path
                        .strip_prefix(r)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    variant.qualifier.as_str(),
                )
            })
            .collect::<HashSet<_>>();
        assert_eq!(
            variants,
            HashSet::from([
                ("assets/icon.png".to_string(), "Flutter asset"),
                ("assets/1.5x/icon.png".to_string(), "Flutter asset · 1.5x"),
                ("assets/2.0x/icon.png".to_string(), "Flutter asset · 2.0x"),
                ("assets/3.0x/icon.png".to_string(), "Flutter asset · 3.0x"),
            ])
        );
    }
    #[test]
    fn inventory_uses_resolution_variants_when_declared_base_is_missing() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        for scale in ["2.0x", "3.0x"] {
            let directory = r.join("assets").join(scale);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("icon.png"), "variant").unwrap();
        }
        std::fs::write(
            r.join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n",
        )
        .unwrap();
        let inventory = scan(r).unwrap();
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].name, "assets/icon.png");
        assert_eq!(inventory[0].variants.len(), 2);
        assert!(
            inventory[0]
                .variants
                .iter()
                .any(|variant| { variant.qualifier == "Flutter asset · 2.0x" })
        );
        assert!(
            inventory[0]
                .variants
                .iter()
                .any(|variant| { variant.qualifier == "Flutter asset · 3.0x" })
        );
    }
    #[test]
    fn inventory_preserves_scale_like_ancestors_and_file_names() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let base = root.join("assets/2.0x/nested/3.0x");
        let variant = root.join("assets/2.0x/nested/1.5x/3.0x");
        for path in [&base, &variant] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"asset").unwrap();
        }
        std::fs::write(
            root.join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n    - assets/2.0x/nested/3.0x\n",
        )
        .unwrap();

        let inventory = scan(root).unwrap();
        assert_eq!(inventory.len(), 1);
        let asset = &inventory[0];
        assert_eq!(asset.name, "assets/2.0x/nested/3.0x");
        assert_eq!(asset.variants.len(), 2);
        assert!(asset.variants.iter().any(|entry| {
            entry.path == variant && entry.qualifier == "Flutter asset · 1.5x"
        }));
        let (_, group) = AssetGroup::from_source(root, &variant).unwrap();
        assert_eq!(manifest_path(&group.base), asset.name);
        assert_eq!(group.files.len(), 2);
    }
    #[test]
    fn import_registers_asset_preserves_comments_and_refuses_escape_or_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), [1u8, 2, 3]).unwrap();
        std::fs::write(
            root.path().join("pubspec.yaml"),
            "name: probe\n# keep this\nflutter:\n  uses-material-design: true\n",
        )
        .unwrap();
        import_asset(root.path(), source.path(), Path::new("assets/icon.png"))
            .unwrap();
        assert!(
            std::fs::read_to_string(root.path().join("pubspec.yaml"))
                .unwrap()
                .contains("# keep this")
        );
        assert_eq!(scan(root.path()).unwrap().len(), 1);
        assert!(
            import_asset(root.path(), source.path(), Path::new("../outside.png"))
                .is_err()
        );
        assert!(
            import_asset(root.path(), source.path(), Path::new("assets/icon.png"))
                .is_err()
        );
    }

    #[test]
    fn asset_registration_preserves_pubspec_formatting_outside_the_inserted_entry() {
        let source = concat!(
            "name: probe\r\n",
            "# top-level note\r\n",
            "flutter:\r\n",
            "   uses-material-design: true\r\n",
            "   assets:\r\n",
            "      # assets header\r\n",
            "      - 'assets/existing/' # keep inline\r\n",
            "\r\n",
            "      # keep later comment\r\n",
            "   fonts:\r\n",
            "     - family: Demo\r\n",
            "       fonts:\r\n",
            "         - asset: fonts/demo.ttf\r\n",
        );
        let expected = concat!(
            "name: probe\r\n",
            "# top-level note\r\n",
            "flutter:\r\n",
            "   uses-material-design: true\r\n",
            "   assets:\r\n",
            "      # assets header\r\n",
            "      - 'assets/existing/' # keep inline\r\n",
            "      - 'assets/new.json'\r\n",
            "\r\n",
            "      # keep later comment\r\n",
            "   fonts:\r\n",
            "     - family: Demo\r\n",
            "       fonts:\r\n",
            "         - asset: fonts/demo.ttf\r\n",
        );
        assert_eq!(register_asset(source, "assets/new.json").unwrap(), expected);
    }

    #[test]
    fn asset_manifest_entries_can_be_renamed_and_removed_without_losing_comments() {
        let source = concat!(
            "name: probe\r\n",
            "flutter:\r\n",
            "   assets:\r\n",
            "      - 'assets/old.png' # keep this note\r\n",
            "   fonts:\r\n",
            "     - family: Demo\r\n",
            "       fonts:\r\n",
            "         - asset: fonts/demo.ttf\r\n",
        );
        let renamed = edit_pubspec_asset(
            source,
            Some("assets/old.png"),
            Some("assets/new.png"),
        )
        .unwrap();
        assert_eq!(renamed, source.replace("assets/old.png", "assets/new.png"));

        let removed =
            edit_pubspec_asset(&renamed, Some("assets/new.png"), None).unwrap();
        assert_eq!(
            removed,
            concat!(
                "name: probe\r\n",
                "flutter:\r\n",
                "   assets:\r\n",
                "      # keep this note\r\n",
                "   fonts:\r\n",
                "     - family: Demo\r\n",
                "       fonts:\r\n",
                "         - asset: fonts/demo.ttf\r\n",
            )
        );
    }

    #[test]
    fn asset_manifest_editor_is_idempotent_and_rejects_flow_style_assets() {
        let source = "name: probe\nflutter:\n  assets:\n    - assets/old.png\n";
        assert_eq!(register_asset(source, "assets/old.png").unwrap(), source);
        assert!(
            register_asset(
                "name: probe\nflutter:\n  assets: [assets/old.png]\n",
                "assets/new.png"
            )
            .is_err()
        );
    }

    #[test]
    fn font_manifest_editor_adds_a_family_without_rewriting_existing_yaml() {
        let source = concat!(
            "name: probe\n",
            "flutter:\n",
            "  # keep the asset section\n",
            "  assets:\n",
            "    - assets/\n",
            "  uses-material-design: true\n",
        );
        let updated = register_font(
            source,
            "Demo Sans",
            "assets/fonts/demo.ttf",
            700,
            "italic",
        )
        .unwrap();
        assert!(updated.starts_with(source));
        assert!(updated.contains("  # keep the asset section\n"));
        assert!(updated.contains("    - family: 'Demo Sans'\n"));
        assert!(
            updated.contains("          weight: 700\n          style: italic\n")
        );
        let document: serde_yaml::Value = serde_yaml::from_str(&updated).unwrap();
        assert_eq!(
            document["flutter"]["fonts"][0]["fonts"][0]["asset"],
            "assets/fonts/demo.ttf"
        );
    }

    #[test]
    fn font_manifest_editor_merges_family_variants_and_preserves_comments() {
        let source = concat!(
            "name: probe\n",
            "flutter:\n",
            "  fonts:\n",
            "    # keep the existing family note\n",
            "    - family: Demo\n",
            "      fonts:\n",
            "        - asset: assets/fonts/demo-regular.ttf\n",
            "          weight: 400\n",
            "  uses-material-design: true\n",
        );
        let updated = register_font(
            source,
            "Demo",
            "assets/fonts/demo-bold.ttf",
            700,
            "normal",
        )
        .unwrap();
        assert!(updated.contains("    # keep the existing family note\n"));
        let document: serde_yaml::Value = serde_yaml::from_str(&updated).unwrap();
        assert_eq!(document["flutter"]["fonts"].as_sequence().unwrap().len(), 1);
        assert_eq!(
            document["flutter"]["fonts"][0]["fonts"]
                .as_sequence()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(document["flutter"]["fonts"][0]["fonts"][1]["weight"], 700);
    }

    #[test]
    fn font_manifest_editor_rejects_ambiguous_yaml_and_invalid_metadata() {
        assert!(
            register_font(
                "name: probe\nflutter:\n  fonts: [{family: Demo}]\n",
                "Demo",
                "assets/fonts/demo.ttf",
                400,
                "normal",
            )
            .is_err()
        );
        assert!(
            register_font(
                "name: probe\nflutter:\n",
                "",
                "assets/fonts/demo.ttf",
                400,
                "normal",
            )
            .is_err()
        );
        assert!(
            register_font(
                "name: probe\nflutter:\n",
                "Demo",
                "../demo.ttf",
                400,
                "normal",
            )
            .is_err()
        );
        assert!(
            register_font(
                "name: probe\nflutter:\n",
                "Demo",
                "assets/fonts/demo.ttf",
                450,
                "normal",
            )
            .is_err()
        );
        assert!(
            register_font(
                "name: probe\nflutter:\n  fonts:\n    - family: 'Demo'\n      fonts:\n        - asset: old.ttf\n          weight: 700\n          style: italic\n",
                "Demo",
                "assets/fonts/new.ttf",
                700,
                "italic",
            )
            .is_err()
        );
        assert!(
            register_font(
                "name: probe\nflutter:\n  fonts:\n    - family: 'Demo'\n      fonts:\n        - asset: assets/fonts/shared.ttf\n          weight: 400\n    - family: 'Other'\n      fonts:\n        - asset: assets/fonts/shared.ttf\n          weight: 400\n",
                "Demo",
                "assets/fonts/shared.ttf",
                400,
                "normal",
            )
            .is_err()
        );
    }

    #[test]
    fn font_manifest_editor_preserves_odd_indentation_and_existing_assets() {
        let source = concat!(
            "name: probe\n",
            "flutter:\n",
            "   assets:\n",
            "      # keep asset indentation and comment\n",
            "      - assets/images/\n",
            "\n",
            "   fonts:\n",
            "     - family: 'Demo'\n",
            "       fonts:\n",
            "         - asset: assets/fonts/demo-regular.ttf\n",
            "           weight: 400\n",
            "           style: normal\n",
        );
        let updated = register_font(
            source,
            "Demo",
            "assets/fonts/demo-italic.ttf",
            400,
            "italic",
        )
        .unwrap();
        assert!(updated.starts_with(source));
        assert!(updated.contains("      # keep asset indentation and comment\n"));
        let document: serde_yaml::Value = serde_yaml::from_str(&updated).unwrap();
        assert_eq!(document["flutter"]["assets"][0], "assets/images/");
        assert_eq!(
            document["flutter"]["fonts"][0]["fonts"]
                .as_sequence()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            document["flutter"]["fonts"][0]["fonts"][1]["style"],
            "italic"
        );
    }

    #[test]
    fn font_inventory_shows_family_weight_and_style() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("assets/fonts")).unwrap();
        std::fs::write(root.path().join("assets/fonts/demo.ttf"), b"font").unwrap();
        std::fs::write(
            root.path().join("pubspec.yaml"),
            concat!(
                "name: probe\n",
                "flutter:\n",
                "  fonts:\n",
                "    - family: Demo\n",
                "      fonts:\n",
                "        - asset: assets/fonts/demo.ttf\n",
                "          weight: 700\n",
                "          style: italic\n",
            ),
        )
        .unwrap();
        let resources = scan(root.path()).unwrap();
        let font = resources
            .iter()
            .find(|resource| resource.kind == Kind::Font)
            .unwrap();
        assert_eq!(font.name, "Demo");
        assert_eq!(font.variants[0].qualifier, "weight 700 · italic");
    }

    #[test]
    fn font_import_apply_and_undo_restore_font_file_and_manifest() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original = "name: probe\nflutter:\n  uses-material-design: true\n";
        std::fs::write(&pubspec, original).unwrap();
        let source = root.path().join("outside/demo.ttf");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"font bytes").unwrap();

        let plan = preview_asset_font_import(
            root.path(),
            &[source],
            Path::new("assets/fonts/"),
            AssetImportConflictPolicy::Skip,
            "Demo",
            700,
            "italic",
        )
        .unwrap();
        assert!(plan.changes_pubspec());
        assert!(plan.details().contains("pubspec.yaml changes:"));
        assert_eq!(std::fs::read_to_string(&pubspec).unwrap(), original);

        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        let imported = root.path().join("assets/fonts/demo.ttf");
        assert_eq!(std::fs::read(&imported).unwrap(), b"font bytes");
        assert!(
            std::fs::read_to_string(&pubspec)
                .unwrap()
                .contains("family: 'Demo'")
        );
        assert!(undo.changes_pubspec());

        undo.revert().unwrap();
        assert!(!imported.exists());
        assert_eq!(std::fs::read(&pubspec).unwrap(), original.as_bytes());
    }

    #[test]
    fn font_import_apply_refuses_source_changes_after_preview() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("pubspec.yaml"),
            "name: probe\nflutter:\n  uses-material-design: true\n",
        )
        .unwrap();
        let source = root.path().join("outside/demo.otf");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"before").unwrap();
        let plan = preview_asset_font_import(
            root.path(),
            std::slice::from_ref(&source),
            Path::new("assets/fonts/"),
            AssetImportConflictPolicy::Skip,
            "Demo",
            400,
            "normal",
        )
        .unwrap();
        std::fs::write(&source, b"after").unwrap();
        assert!(matches!(
            apply_asset_import_with_undo(plan),
            Err(error) if error.contains("source changed after preview")
        ));
        assert!(!root.path().join("assets/fonts/demo.otf").exists());
    }

    #[test]
    fn asset_import_preview_is_read_only_and_folder_destination_uses_filename() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original = "name: probe\nflutter:\n  uses-material-design: true\n";
        std::fs::write(&pubspec, original).unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, [1_u8, 2, 3]).unwrap();
        let plan = preview_asset_import(root.path(), &source, Path::new("assets/"))
            .unwrap();
        assert!(plan.changes_pubspec());
        assert!(plan.details().contains("to assets/icon.png"));
        assert!(plan.details().contains("+     - 'assets/icon.png'"));
        assert!(plan.details().contains("pubspec.yaml changes:"));
        assert!(!root.path().join("assets").exists());
        assert_eq!(std::fs::read_to_string(&pubspec).unwrap(), original);

        apply_asset_import(plan).unwrap();
        assert!(root.path().join("assets").is_dir());
        assert!(root.path().join("assets/icon.png").is_file());
        assert!(
            std::fs::read_to_string(&pubspec)
                .unwrap()
                .contains("assets/icon.png")
        );
    }

    #[test]
    fn asset_import_undo_restores_files_and_pubspec_byte_for_byte() {
        let root = tempfile::tempdir().unwrap();
        let original = concat!(
            "name: probe\r\n",
            "# preserve this comment\r\n",
            "flutter:\r\n",
            "   uses-material-design: true\r\n",
        );
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(&pubspec, original).unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"imported image").unwrap();

        let plan = preview_asset_import(root.path(), &source, Path::new("assets/"))
            .unwrap();
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        let imported = root.path().join("assets/icon.png");
        assert_eq!(std::fs::read(&imported).unwrap(), b"imported image");
        assert!(
            std::fs::read_to_string(&pubspec)
                .unwrap()
                .contains("assets/icon.png")
        );
        assert!(undo.changes_pubspec());

        undo.revert().unwrap();

        assert!(!imported.exists());
        assert!(!root.path().join("assets").exists());
        assert_eq!(std::fs::read(&pubspec).unwrap(), original.as_bytes());
        assert!(root.path().join(ASSET_IMPORT_UNDO_METADATA).is_file());
    }

    #[test]
    fn asset_import_cleans_superseded_and_reverted_backups() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("pubspec.yaml"),
            "name: probe\nflutter:\n  assets:\n",
        )
        .unwrap();
        let source_dir = root.path().join("outside");
        std::fs::create_dir_all(&source_dir).unwrap();
        let first_source = source_dir.join("first.png");
        std::fs::write(&first_source, b"first asset").unwrap();
        let first = apply_asset_import_with_undo(
            preview_asset_import(root.path(), &first_source, Path::new("assets/"))
                .unwrap(),
        )
        .unwrap()
        .unwrap();
        let backup_root = root.path().join(ASSET_IMPORT_BACKUPS);
        let first_backup = backup_root.join(&first.backup_id);
        assert!(first_backup.is_dir());

        let second_source = source_dir.join("second.png");
        std::fs::write(&second_source, b"second asset").unwrap();
        let second = apply_asset_import_with_undo(
            preview_asset_import(root.path(), &second_source, Path::new("assets/"))
                .unwrap(),
        )
        .unwrap()
        .unwrap();
        let second_backup = backup_root.join(&second.backup_id);
        assert!(!first_backup.exists());
        assert!(second_backup.is_dir());

        second.revert().unwrap();
        assert!(!second_backup.exists());
        assert!(root.path().join("assets/first.png").is_file());
        assert!(!root.path().join("assets/second.png").exists());
    }

    #[test]
    fn asset_import_undo_refuses_to_overwrite_a_user_edit() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original = "name: probe\nflutter:\n  assets:\n";
        std::fs::write(&pubspec, original).unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"imported image").unwrap();

        let plan = preview_asset_import(root.path(), &source, Path::new("assets/"))
            .unwrap();
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        let imported = root.path().join("assets/icon.png");
        std::fs::write(&imported, b"user edit").unwrap();
        let changed_manifest = std::fs::read(&pubspec).unwrap();

        assert!(undo.revert().is_err());
        assert_eq!(std::fs::read(&imported).unwrap(), b"user edit");
        assert_eq!(std::fs::read(&pubspec).unwrap(), changed_manifest);
    }

    #[test]
    fn asset_import_replace_restores_previous_file_bytes_with_undo() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n";
        std::fs::write(&pubspec, original_manifest).unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let destination = assets.join("icon.png");
        let original_file = b"old asset bytes\r\n";
        std::fs::write(&destination, original_file).unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"replacement bytes").unwrap();

        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            &[source],
            Path::new("assets/"),
            AssetImportConflictPolicy::Replace,
        )
        .unwrap();
        assert!(
            plan.details()
                .contains("Replace icon.png at assets/icon.png")
        );
        assert!(
            plan.details()
                .contains("0 file(s) to copy; 1 to replace; 0 skipped.")
        );
        assert!(!plan.changes_pubspec());
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"replacement bytes");

        undo.revert().unwrap();

        assert_eq!(std::fs::read(&destination).unwrap(), original_file);
        assert_eq!(
            std::fs::read(&pubspec).unwrap(),
            original_manifest.as_bytes()
        );
    }

    #[test]
    fn asset_import_replace_refuses_a_destination_changed_after_preview() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n";
        std::fs::write(&pubspec, original_manifest).unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let destination = assets.join("icon.png");
        std::fs::write(&destination, "original").unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, "replacement").unwrap();
        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            &[source],
            Path::new("assets/"),
            AssetImportConflictPolicy::Replace,
        )
        .unwrap();
        std::fs::write(&destination, "user change after preview").unwrap();

        assert!(apply_asset_import_with_undo(plan).is_err());
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "user change after preview"
        );
        assert_eq!(std::fs::read_to_string(pubspec).unwrap(), original_manifest);
    }

    #[test]
    fn asset_replace_preserves_target_path_and_undoes_bytes() {
        let root = tempfile::tempdir().unwrap();
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n";
        std::fs::write(root.path().join("pubspec.yaml"), original_manifest).unwrap();
        let target = root.path().join("assets/icon.png");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"original bytes").unwrap();
        let source = root.path().join("outside/revised-icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"replacement bytes").unwrap();

        let plan = preview_asset_replace(root.path(), &source, &target).unwrap();
        assert!(plan.details().contains("assets/icon.png"));
        assert!(plan.details().contains("revised-icon.png"));
        assert!(!plan.changes_pubspec());
        assert_eq!(std::fs::read(&target).unwrap(), b"original bytes");

        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"replacement bytes");
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            original_manifest.as_bytes()
        );

        undo.revert().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"original bytes");
    }

    #[test]
    fn asset_replace_refuses_changed_source_and_target_after_preview() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("assets/icon.png");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"original bytes").unwrap();
        let source = root.path().join("outside/revised-icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"replacement bytes").unwrap();

        let source_plan =
            preview_asset_replace(root.path(), &source, &target).unwrap();
        std::fs::write(&source, b"changed source").unwrap();
        assert!(apply_asset_import_with_undo(source_plan).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"original bytes");

        std::fs::write(&source, b"replacement bytes").unwrap();
        let target_plan =
            preview_asset_replace(root.path(), &source, &target).unwrap();
        std::fs::write(&target, b"changed target").unwrap();
        assert!(apply_asset_import_with_undo(target_plan).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"changed target");
    }

    #[test]
    fn asset_replace_rejects_non_asset_targets_and_extension_changes() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("assets/icon.png");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"original bytes").unwrap();
        let source = root.path().join("outside/icon.jpg");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"replacement bytes").unwrap();
        assert!(preview_asset_replace(root.path(), &target, &target).is_err());
        assert!(preview_asset_replace(root.path(), &source, &target).is_err());

        let outside_target = root.path().join("lib/icon.png");
        std::fs::create_dir_all(outside_target.parent().unwrap()).unwrap();
        std::fs::write(&outside_target, b"outside bytes").unwrap();
        let matching_source = root.path().join("outside/icon.png");
        std::fs::write(&matching_source, b"replacement bytes").unwrap();
        assert!(
            preview_asset_replace(root.path(), &matching_source, &outside_target)
                .is_err()
        );
    }

    #[test]
    fn batch_replace_skips_duplicate_destinations_in_the_selection() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n";
        std::fs::write(&pubspec, original_manifest).unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let destination = assets.join("icon.png");
        std::fs::write(&destination, "original").unwrap();
        let first_source = sources.path().join("first/icon.png");
        let second_source = sources.path().join("second/icon.png");
        std::fs::create_dir_all(first_source.parent().unwrap()).unwrap();
        std::fs::create_dir_all(second_source.parent().unwrap()).unwrap();
        std::fs::write(&first_source, "first replacement").unwrap();
        std::fs::write(&second_source, "second replacement").unwrap();

        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            &[first_source, second_source],
            Path::new("assets/"),
            AssetImportConflictPolicy::Replace,
        )
        .unwrap();
        assert!(
            plan.details()
                .contains("Replace icon.png at assets/icon.png")
        );
        assert!(
            plan.details()
                .contains("another selected file already targets this path")
        );
        assert!(
            plan.details()
                .contains("0 file(s) to copy; 1 to replace; 1 skipped.")
        );
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        assert_eq!(
            std::fs::read_to_string(&destination).unwrap(),
            "first replacement"
        );

        undo.revert().unwrap();

        assert_eq!(std::fs::read_to_string(destination).unwrap(), "original");
        assert_eq!(std::fs::read_to_string(pubspec).unwrap(), original_manifest);
    }

    #[test]
    fn asset_import_does_not_offer_pub_get_when_manifest_is_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(
            &pubspec,
            "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n",
        )
        .unwrap();
        let source = root.path().join("outside/icon.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, [1_u8, 2, 3]).unwrap();

        let plan = preview_asset_import(root.path(), &source, Path::new("assets/"))
            .unwrap();

        assert!(!plan.changes_pubspec());
    }

    #[test]
    fn batch_asset_import_skips_existing_targets_and_registers_only_copied_files() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(&pubspec, "name: probe\nflutter:\n  assets:\n").unwrap();
        std::fs::create_dir_all(root.path().join("assets")).unwrap();
        std::fs::write(root.path().join("assets/existing.png"), "keep this")
            .unwrap();
        let existing_source = sources.path().join("existing.png");
        let fresh_source = sources.path().join("fresh.png");
        let duplicate_source_dir = sources.path().join("another-folder");
        std::fs::create_dir_all(&duplicate_source_dir).unwrap();
        let duplicate_source = duplicate_source_dir.join("fresh.png");
        std::fs::write(&existing_source, "replacement").unwrap();
        std::fs::write(&fresh_source, "new asset").unwrap();
        std::fs::write(&duplicate_source, "duplicate name").unwrap();

        let plan = preview_asset_import_batch(
            root.path(),
            &[existing_source, fresh_source, duplicate_source],
            Path::new("assets/"),
        )
        .unwrap();
        assert!(plan.details().contains("Skip existing.png"));
        assert!(plan.details().contains("Copy fresh.png"));
        assert!(plan.details().contains("Skip fresh.png"));
        assert!(
            plan.details()
                .contains("1 file(s) to copy; 0 to replace; 2 skipped.")
        );
        apply_asset_import(plan).unwrap();

        assert_eq!(
            std::fs::read_to_string(root.path().join("assets/existing.png"))
                .unwrap(),
            "keep this"
        );
        assert_eq!(
            std::fs::read_to_string(root.path().join("assets/fresh.png")).unwrap(),
            "new asset"
        );
        let manifest = std::fs::read_to_string(pubspec).unwrap();
        assert!(manifest.contains("assets/fresh.png"));
        assert!(!manifest.contains("assets/existing.png"));
    }

    #[test]
    fn batch_asset_import_keep_both_suffixes_existing_and_duplicate_names() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(&pubspec, "name: probe\nflutter:\n  assets:\n").unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("icon.png"), "keep original").unwrap();
        std::fs::write(assets.join("icon_2.png"), "keep suffix").unwrap();
        let first_source = sources.path().join("first/icon.png");
        let second_source = sources.path().join("second/icon.png");
        std::fs::create_dir_all(first_source.parent().unwrap()).unwrap();
        std::fs::create_dir_all(second_source.parent().unwrap()).unwrap();
        std::fs::write(&first_source, "first import").unwrap();
        std::fs::write(&second_source, "second import").unwrap();

        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            &[first_source, second_source],
            Path::new("assets/"),
            AssetImportConflictPolicy::KeepBoth,
        )
        .unwrap();
        assert!(
            plan.details()
                .contains("Keep both icon.png → assets/icon_3.png")
        );
        assert!(
            plan.details()
                .contains("Keep both icon.png → assets/icon_4.png")
        );
        assert!(
            plan.details()
                .contains("2 file(s) to copy; 0 to replace; 0 skipped.")
        );
        apply_asset_import(plan).unwrap();

        assert_eq!(
            std::fs::read_to_string(assets.join("icon.png")).unwrap(),
            "keep original"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("icon_2.png")).unwrap(),
            "keep suffix"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("icon_3.png")).unwrap(),
            "first import"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("icon_4.png")).unwrap(),
            "second import"
        );
        let manifest = std::fs::read_to_string(pubspec).unwrap();
        assert!(manifest.contains("assets/icon_3.png"));
        assert!(manifest.contains("assets/icon_4.png"));
        assert!(!manifest.contains("assets/icon.png"));
    }

    #[test]
    fn duplicate_asset_uses_keep_both_and_is_reversible() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/images/icon.png\n";
        std::fs::write(&pubspec, original_manifest).unwrap();
        let assets = root.path().join("assets/images");
        std::fs::create_dir_all(&assets).unwrap();
        let source = assets.join("icon.png");
        std::fs::write(&source, b"original asset").unwrap();

        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            std::slice::from_ref(&source),
            Path::new("assets/images/"),
            AssetImportConflictPolicy::KeepBoth,
        )
        .unwrap();
        assert!(
            plan.details()
                .contains("Keep both icon.png → assets/images/icon_2.png")
        );
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        let duplicate = assets.join("icon_2.png");
        assert_eq!(std::fs::read(&source).unwrap(), b"original asset");
        assert_eq!(std::fs::read(&duplicate).unwrap(), b"original asset");
        assert!(
            std::fs::read_to_string(&pubspec)
                .unwrap()
                .contains("assets/images/icon_2.png")
        );

        undo.revert().unwrap();

        assert!(!duplicate.exists());
        assert_eq!(std::fs::read(&source).unwrap(), b"original asset");
        assert_eq!(
            std::fs::read(&pubspec).unwrap(),
            original_manifest.as_bytes()
        );
    }

    #[test]
    fn duplicate_asset_group_preserves_scales_and_is_reversible() {
        let root = tempfile::tempdir().unwrap();
        let original_manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/images/icon.png\n";
        std::fs::write(root.path().join("pubspec.yaml"), original_manifest).unwrap();
        let assets = root.path().join("assets/images");
        let scale_dir = assets.join("2.0x");
        std::fs::create_dir_all(&scale_dir).unwrap();
        let source = assets.join("icon.png");
        let scale_source = scale_dir.join("icon.png");
        std::fs::write(&source, b"base icon").unwrap();
        std::fs::write(&scale_source, b"high resolution icon").unwrap();
        let occupied = scale_dir.join("icon_2.png");
        std::fs::write(&occupied, b"keep this collision").unwrap();
        let variants = scan(root.path())
            .unwrap()
            .into_iter()
            .find(|resource| resource.kind == Kind::Asset)
            .unwrap()
            .variants;

        let plan = preview_asset_group_duplicate(
            root.path(),
            &variants,
            Path::new("assets/images"),
        )
        .unwrap();
        assert!(plan.details().contains("assets/images/icon_3.png"));
        assert!(plan.details().contains("assets/images/2.0x/icon_3.png"));
        let undo = apply_asset_import_with_undo(plan).unwrap().unwrap();
        let duplicate = assets.join("icon_3.png");
        let scale_duplicate = scale_dir.join("icon_3.png");
        let manifest =
            std::fs::read_to_string(root.path().join("pubspec.yaml")).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), b"base icon");
        assert_eq!(
            std::fs::read(&scale_source).unwrap(),
            b"high resolution icon"
        );
        assert_eq!(std::fs::read(&duplicate).unwrap(), b"base icon");
        assert_eq!(
            std::fs::read(&scale_duplicate).unwrap(),
            b"high resolution icon"
        );
        assert_eq!(std::fs::read(&occupied).unwrap(), b"keep this collision");
        assert!(manifest.contains("assets/images/icon_3.png"));
        assert!(!manifest.contains("assets/images/2.0x/icon_3.png"));

        undo.revert().unwrap();

        assert!(!duplicate.exists());
        assert!(!scale_duplicate.exists());
        assert_eq!(std::fs::read(&occupied).unwrap(), b"keep this collision");
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            original_manifest.as_bytes()
        );
    }

    #[test]
    fn duplicate_asset_group_preserves_missing_base_and_guards_new_scales() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let pubspec = root.join("pubspec.yaml");
        let manifest = "name: probe\nflutter:\n  assets:\n    - assets/icon.png\n";
        std::fs::write(&pubspec, manifest).unwrap();
        let two = root.join("assets/2.0x");
        let three = root.join("assets/3.0x");
        for dir in [&two, &three] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(two.join("icon.png"), b"2x").unwrap();
        let variants = scan(root).unwrap().remove(0).variants;

        let stale =
            preview_asset_group_duplicate(root, &variants, Path::new("assets"))
                .unwrap();
        std::fs::write(three.join("icon.png"), b"3x").unwrap();
        assert!(stale.apply().is_err());
        assert!(!two.join("icon_2.png").exists());

        let plan =
            preview_asset_group_duplicate(root, &variants, Path::new("assets"))
                .unwrap();
        let undo = plan.apply().unwrap().unwrap();
        assert!(!root.join("assets/icon_2.png").exists());
        assert_eq!(std::fs::read(two.join("icon_2.png")).unwrap(), b"2x");
        assert_eq!(std::fs::read(three.join("icon_2.png")).unwrap(), b"3x");
        assert!(
            std::fs::read_to_string(&pubspec)
                .unwrap()
                .contains("assets/icon_2.png")
        );

        undo.revert().unwrap();
        assert!(!two.join("icon_2.png").exists());
        assert!(!three.join("icon_2.png").exists());
        assert_eq!(std::fs::read_to_string(&pubspec).unwrap(), manifest);
    }

    #[test]
    fn duplicate_asset_group_rejects_stale_variant_sources() {
        let root = tempfile::tempdir().unwrap();
        let manifest =
            "name: probe\nflutter:\n  assets:\n    - assets/images/icon.png\n";
        std::fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        let assets = root.path().join("assets/images");
        let scale_dir = assets.join("2.0x");
        std::fs::create_dir_all(&scale_dir).unwrap();
        std::fs::write(assets.join("icon.png"), b"base icon").unwrap();
        let scale_source = scale_dir.join("icon.png");
        std::fs::write(&scale_source, b"original scale").unwrap();
        let variants = scan(root.path())
            .unwrap()
            .into_iter()
            .find(|resource| resource.kind == Kind::Asset)
            .unwrap()
            .variants;
        let plan = preview_asset_group_duplicate(
            root.path(),
            &variants,
            Path::new("assets/images"),
        )
        .unwrap();
        std::fs::write(&scale_source, b"changed after preview").unwrap();

        assert!(plan.apply().is_err());
        assert!(!assets.join("icon_2.png").exists());
        assert!(!scale_dir.join("icon_2.png").exists());
        assert_eq!(
            std::fs::read_to_string(root.path().join("pubspec.yaml")).unwrap(),
            manifest
        );
    }

    #[test]
    fn asset_delete_warns_about_dart_references_and_reverts_exact_manifest_edit() {
        let root = tempfile::tempdir().unwrap();
        let original_manifest = "# keep this comment\nname: probe\nflutter:\n  assets:\n    # keep this too\n    - assets/images/icon.png # preserve this note\n";
        std::fs::write(root.path().join("pubspec.yaml"), original_manifest).unwrap();
        let asset = root.path().join("assets/images/icon.png");
        std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
        std::fs::write(&asset, b"icon bytes").unwrap();
        let dart = root.path().join("lib/main.dart");
        std::fs::create_dir_all(dart.parent().unwrap()).unwrap();
        std::fs::write(
            &dart,
            "const image = AssetImage('assets/images/icon.png');\n",
        )
        .unwrap();

        let plan = preview_asset_delete(root.path(), &asset, true).unwrap();
        assert!(plan.has_manifest_entry());
        assert!(plan.changes_pubspec());
        assert!(
            plan.details()
                .contains("1 possible literal Dart path match")
        );
        assert!(plan.details().contains("lib/main.dart:1"));
        assert!(plan.details().contains("--- current: pubspec.yaml"));
        assert!(plan.details().contains("-    - assets/images/icon.png"));
        let undo = plan.apply().unwrap();

        assert!(!asset.exists());
        let changed_manifest =
            std::fs::read_to_string(root.path().join("pubspec.yaml")).unwrap();
        assert!(changed_manifest.contains("# keep this comment"));
        assert!(changed_manifest.contains("# keep this too"));
        assert!(!changed_manifest.contains("assets/images/icon.png"));

        undo.revert().unwrap();

        assert_eq!(std::fs::read(&asset).unwrap(), b"icon bytes");
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            original_manifest.as_bytes()
        );
    }

    #[test]
    fn asset_delete_removes_variants_without_a_physical_base_and_reverts() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let pubspec = root.join("pubspec.yaml");
        let manifest = "name: probe\r\nflutter:\r\n  assets:\r\n    # keep\r\n    - 'assets/icon.png'\r\n";
        std::fs::write(&pubspec, manifest).unwrap();
        let variant = root.join("assets/2.0x/icon.png");
        let sibling = root.join("assets/3.0x/icon.png");
        for path in [&variant, &sibling] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(&variant, b"2x").unwrap();
        std::fs::write(&sibling, b"3x").unwrap();
        std::fs::write(
            root.join("app.dart"),
            "const a = 'assets/icon.png';\nconst b = 'assets/3.0x/icon.png';",
        )
        .unwrap();
        let plan = preview_asset_delete(root, &variant, true).unwrap();
        assert_eq!(plan.file_paths().count(), 2);
        assert!(
            plan.details()
                .contains("2 possible literal Dart path match")
        );
        assert_eq!(std::fs::read_to_string(&pubspec).unwrap(), manifest);

        let undo = plan.apply().unwrap();
        assert!(!variant.exists() && !sibling.exists());
        let edited = std::fs::read_to_string(&pubspec).unwrap();
        assert!(edited.contains("# keep\r\n"));
        assert!(!edited.contains("assets/icon.png"));

        undo.revert().unwrap();
        assert_eq!(std::fs::read(variant).unwrap(), b"2x");
        assert_eq!(std::fs::read(sibling).unwrap(), b"3x");
        assert_eq!(std::fs::read_to_string(pubspec).unwrap(), manifest);
        assert!(!root.join("assets/icon.png").exists());
    }

    #[test]
    fn asset_delete_refuses_a_variant_added_after_review() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let base = root.join("assets/icon.png");
        std::fs::create_dir_all(base.parent().unwrap()).unwrap();
        std::fs::write(&base, b"base").unwrap();
        std::fs::write(root.join("pubspec.yaml"), "name: probe\n").unwrap();
        let plan = preview_asset_delete(root, &base, false).unwrap();

        let variant = root.join("assets/2.0x/icon.png");
        std::fs::create_dir_all(variant.parent().unwrap()).unwrap();
        std::fs::write(&variant, b"late").unwrap();
        assert!(plan.apply().is_err());
        assert_eq!(std::fs::read(base).unwrap(), b"base");
        assert_eq!(std::fs::read(variant).unwrap(), b"late");
    }

    #[test]
    fn asset_delete_does_not_remove_folder_declaration_from_pubspec() {
        let root = tempfile::tempdir().unwrap();
        let manifest = "name: probe\nflutter:\n  assets:\n    - assets/images/\n";
        std::fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        let asset = root.path().join("assets/images/icon.png");
        std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
        std::fs::write(&asset, b"icon bytes").unwrap();

        let plan = preview_asset_delete(root.path(), &asset, false).unwrap();

        assert!(!plan.has_manifest_entry());
        assert!(!plan.changes_pubspec());
        assert!(
            plan.details()
                .contains("folder declaration will be preserved")
        );
        assert!(preview_asset_delete(root.path(), &asset, true).is_err());
        assert_eq!(
            std::fs::read_to_string(root.path().join("pubspec.yaml")).unwrap(),
            manifest
        );
    }

    #[test]
    fn keep_both_import_rejects_a_collision_created_after_preview() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        let original_manifest = "name: probe\nflutter:\n  assets:\n";
        std::fs::write(&pubspec, original_manifest).unwrap();
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("icon.png"), "keep original").unwrap();
        let source = sources.path().join("icon.png");
        std::fs::write(&source, "import").unwrap();

        let plan = preview_asset_import_batch_with_policy(
            root.path(),
            &[source],
            Path::new("assets/"),
            AssetImportConflictPolicy::KeepBoth,
        )
        .unwrap();
        assert!(plan.details().contains("assets/icon_2.png"));
        std::fs::write(assets.join("icon_2.png"), "appeared after preview").unwrap();

        assert!(apply_asset_import(plan).is_err());
        assert_eq!(
            std::fs::read_to_string(assets.join("icon_2.png")).unwrap(),
            "appeared after preview"
        );
        assert_eq!(std::fs::read_to_string(pubspec).unwrap(), original_manifest);
    }

    #[test]
    fn stale_manifest_prevents_every_file_in_a_batch_from_being_copied() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(&pubspec, "name: probe\nflutter:\n  assets:\n").unwrap();
        let first = sources.path().join("first.png");
        let second = sources.path().join("second.png");
        std::fs::write(&first, "first").unwrap();
        std::fs::write(&second, "second").unwrap();
        let plan = preview_asset_import_batch(
            root.path(),
            &[first, second],
            Path::new("assets/"),
        )
        .unwrap();
        std::fs::write(&pubspec, "name: changed\nflutter:\n  assets:\n").unwrap();

        assert!(apply_asset_import(plan).is_err());
        assert!(!root.path().join("assets/first.png").exists());
        assert!(!root.path().join("assets/second.png").exists());
    }

    #[test]
    fn asset_import_plan_rejects_stale_manifest_and_new_destination_collisions() {
        let root = tempfile::tempdir().unwrap();
        let pubspec = root.path().join("pubspec.yaml");
        std::fs::write(&pubspec, "name: probe\nflutter:\n  assets:\n").unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), [7_u8, 8, 9]).unwrap();

        let stale_plan = preview_asset_import(
            root.path(),
            source.path(),
            Path::new("assets/icon.png"),
        )
        .unwrap();
        std::fs::write(&pubspec, "name: changed\nflutter:\n  assets:\n").unwrap();
        assert!(apply_asset_import(stale_plan).is_err());
        assert!(!root.path().join("assets/icon.png").exists());

        let collision_plan = preview_asset_import(
            root.path(),
            source.path(),
            Path::new("assets/icon.png"),
        )
        .unwrap();
        std::fs::create_dir_all(root.path().join("assets")).unwrap();
        std::fs::write(root.path().join("assets/icon.png"), "keep existing")
            .unwrap();
        assert!(apply_asset_import(collision_plan).is_err());
        assert_eq!(
            std::fs::read_to_string(root.path().join("assets/icon.png")).unwrap(),
            "keep existing"
        );
    }
}

#[cfg(test)]
mod creation_tests {
    use super::*;
    #[test]
    fn creates_values_escapes_xml_and_refuses_duplicate_names() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("pubspec.yaml"), "name: probe\n").unwrap();
        create_value(
            root.path(),
            "android/app",
            Kind::String,
            "title",
            "Hello & Flutter",
        )
        .unwrap();
        create_value(root.path(), "android/app", Kind::Color, "accent", "#FFC107")
            .unwrap();
        assert!(
            create_value(
                root.path(),
                "android/app",
                Kind::Color,
                "accent",
                "#FFFFFF"
            )
            .is_err()
        );
        assert!(
            create_value(
                root.path(),
                "android/app",
                Kind::String,
                "../outside",
                "bad"
            )
            .is_err()
        );
        let data = scan(root.path()).unwrap();
        assert!(
            data.iter().any(|r| r.kind == Kind::String
                && r.variants[0].value == "Hello & Flutter")
        );
    }
}

#[cfg(test)]
mod drawable_tests {
    use super::*;
    #[test]
    fn layers_shapes_references_and_argb_are_rendered() {
        assert_eq!(
            svg_color("@android:color/white").as_deref(),
            Some("#FFFFFFFF")
        );
        let dir = tempfile::tempdir().unwrap();
        let res = dir.path();
        std::fs::create_dir(res.join("drawable")).unwrap();
        std::fs::create_dir(res.join("values")).unwrap();
        std::fs::write(
            res.join("values/colors.xml"),
            "<resources><color name=\"accent\">#80FF0000</color></resources>",
        )
        .unwrap();
        let path = res.join("drawable/background.xml");
        std::fs::write(&path,r##"<layer-list xmlns:android="http://schemas.android.com/apk/res/android"><item><shape><solid android:color="@color/accent"/><corners android:radius="4dp"/></shape></item></layer-list>"##).unwrap();
        let svg = vector(&path).unwrap();
        assert!(svg.contains("#FF000080"));
        assert!(svg.contains("M4,0"));
        std::fs::write(&path,r##"<selector xmlns:android="http://schemas.android.com/apk/res/android"><item android:state_pressed="true"><shape><solid android:color="#FF0000"/></shape></item><item><shape android:shape="oval"><solid android:color="#00FF00"/></shape></item></selector>"##).unwrap();
        let svg = vector(&path).unwrap();
        assert!(svg.contains("ellipse"));
        assert!(!svg.contains("#FF0000FF"));
    }
    #[test]
    fn cycles_are_bounded_and_vector_strokes_keep_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drawable");
        std::fs::create_dir(&path).unwrap();
        let file = path.join("self.xml");
        std::fs::write(&file,r##"<layer-list xmlns:android="http://schemas.android.com/apk/res/android"><item android:drawable="@drawable/self"/></layer-list>"##).unwrap();
        assert!(vector(&file).unwrap().len() < 2000);
        std::fs::write(&file,r##"<vector xmlns:android="http://schemas.android.com/apk/res/android" android:viewportWidth="48" android:viewportHeight="48"><group android:rotation="90"><path android:pathData="M0,0L24,24" android:strokeColor="#800000FF" android:strokeWidth="2"/></group></vector>"##).unwrap();
        let svg = vector(&file).unwrap();
        assert!(svg.contains("#0000FF80"));
        assert!(svg.contains("rotate(90"));
        assert!(svg.contains("stroke-width=\"2\""));
    }
}

#[cfg(test)]
mod complex_drawable_tests {
    use super::*;
    #[test]
    fn gradient_inset_bitmap_and_ordered_clip_are_rendered() {
        let dir = tempfile::tempdir().unwrap();
        let drawable = dir.path().join("drawable");
        std::fs::create_dir(&drawable).unwrap();
        let path = drawable.join("complex.xml");
        std::fs::write(&path,r##"<inset xmlns:android="http://schemas.android.com/apk/res/android" android:insetLeft="3dp" android:insetTop="2dp"><shape><gradient android:startColor="#FF0000" android:centerColor="#00FF00" android:endColor="#0000FF" android:angle="90"/></shape></inset>"##).unwrap();
        let svg = vector(&path).unwrap();
        assert!(svg.contains("width=\"21\""));
        assert!(svg.contains("linearGradient"));
        assert!(svg.contains("offset=\"0.5\""));
        assert!(svg.contains("url(#gradient"));
        std::fs::write(drawable.join("pixel.png"), [137, 80, 78, 71]).unwrap();
        std::fs::write(&path,r##"<bitmap xmlns:android="http://schemas.android.com/apk/res/android" android:src="@drawable/pixel"/>"##).unwrap();
        assert!(
            vector(&path)
                .unwrap()
                .contains("data:image/png;base64,iVBORw==")
        );
        std::fs::write(&path,r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"><path android:pathData="M0,0L24,24"/><clip-path android:pathData="M0,0h12v24H0z"/><path android:pathData="M0,0h24v24H0z" android:fillColor="#FFFFFF"/></vector>"##).unwrap();
        let svg = vector(&path).unwrap();
        assert!(svg.find("M0,0L24,24").unwrap() < svg.find("clipPath").unwrap());
        assert!(svg.contains("clip-path=\"url(#clip"));
        assert!(svg.ends_with("</g></svg>"));
    }
}

#[cfg(test)]
mod remaining_drawable_tests {
    use super::*;
    #[test]
    fn sweep_and_individual_corners_render_with_root_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.xml");
        std::fs::write(&path,r##"<shape xmlns:android="http://schemas.android.com/apk/res/android"><gradient android:type="sweep" android:startColor="#FF0000" android:endColor="#0000FF"/><corners android:topLeftRadius="8dp" android:bottomRightRadius="2dp"/></shape>"##).unwrap();
        let svg = vector(&path).unwrap();
        assert!(svg.contains("<pattern"));
        assert!(svg.contains("M8,0"));
        assert!(svg.contains("Q24,24 22,24"));
        std::fs::write(&path,r##"<vector xmlns:android="http://schemas.android.com/apk/res/android" android:alpha="0.5"><path android:pathData="M0,0L24,24" android:fillColor="#FFFFFF"/></vector>"##).unwrap();
        assert!(vector(&path).unwrap().contains("opacity=\"0.5\""));
    }
}
