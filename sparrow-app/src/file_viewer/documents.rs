//! Bounded readers for paged documents and EPUB chapters.
use std::{fs::File, io::Read, path::Path, process::Command, time::Duration};

use floem::peniko::Image;

use crate::widgets::file_picker::preview::{
    Media, render_media, run_preview_command,
};

pub(super) fn office_page(path: &Path, page: u32) -> Result<Image, String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let profile = url::Url::from_directory_path(temp.path().join("profile"))
        .map_err(|_| "Could not prepare document conversion.".to_string())?;
    let profile_path = temp.path().join("profile/user");
    std::fs::create_dir_all(&profile_path).map_err(|error| error.to_string())?;
    std::fs::write(
        profile_path.join("registrymodifications.xcu"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry">
<item oor:path="/org.openoffice.Office.Common/Security/Scripting">
<prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop>
</item>
</oor:items>"#,
    )
    .map_err(|error| error.to_string())?;
    run_preview_command(
        Command::new("libreoffice")
            .arg(format!("-env:UserInstallation={profile}"))
            .args([
                "--headless",
                "--norestore",
                "--convert-to",
                "pdf",
                "--outdir",
            ])
            .arg(temp.path())
            .arg(path),
        Duration::from_secs(15),
    )?;
    let target = temp
        .path()
        .join(path.file_stem().unwrap_or_default())
        .with_extension("pdf");
    if !target.is_file() {
        return Err("LibreOffice could not convert this document. Open it in an associated application.".into());
    }
    render_media(&target, page, Media::Pdf)
}

fn read_entry<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<String, String> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let entry = zip.by_name(name).map_err(|error| error.to_string())?;
    if entry.size() > LIMIT {
        return Err("The EPUB entry exceeds the preview size limit.".into());
    }
    let mut markup = String::new();
    entry
        .take(LIMIT + 1)
        .read_to_string(&mut markup)
        .map_err(|error| error.to_string())?;
    if markup.len() as u64 > LIMIT {
        return Err("The EPUB entry exceeds the preview size limit.".into());
    }
    Ok(markup)
}

fn xml(source: &str) -> Result<roxmltree::Document<'_>, String> {
    roxmltree::Document::parse(source).map_err(|error| error.to_string())
}

pub(super) fn epub_chapter(path: &Path, chapter: u32) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let package = xml(&container)?
        .descendants()
        .find(|node| node.has_tag_name("rootfile"))
        .and_then(|node| node.attribute("full-path"))
        .ok_or("The EPUB package is missing.")?
        .to_string();
    let manifest = read_entry(&mut zip, &package)?;
    let manifest = xml(&manifest)?;
    let item_id = manifest
        .descendants()
        .filter(|node| node.has_tag_name("itemref"))
        .nth(chapter as usize)
        .and_then(|node| node.attribute("idref"))
        .ok_or("This chapter is unavailable.")?;
    let target = manifest
        .descendants()
        .find(|node| {
            node.has_tag_name("item") && node.attribute("id") == Some(item_id)
        })
        .and_then(|node| node.attribute("href"))
        .ok_or("The chapter is missing from the EPUB manifest.")?;
    let base = url::Url::parse("https://epub.invalid/")
        .unwrap()
        .join(&package)
        .map_err(|e| e.to_string())?;
    let target = base.join(target).map_err(|e| e.to_string())?;
    if target.host_str() != Some("epub.invalid") {
        return Err("The chapter is outside the EPUB archive.".into());
    }
    let encoded = target.path().trim_start_matches('/');
    let decoded = percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .map_err(|e| e.to_string())?;
    let markup = read_entry(&mut zip, &decoded)?;
    let html = xml(&markup)?;
    let body = html
        .descendants()
        .find(|node| node.has_tag_name("body"))
        .unwrap_or_else(|| html.root_element());
    let mut text = String::new();
    for node in body.descendants() {
        if node.ancestors().any(|parent| {
            parent.has_tag_name("script") || parent.has_tag_name("style")
        }) {
            continue;
        }
        if node.is_element()
            && matches!(
                node.tag_name().name(),
                "p" | "h1" | "h2" | "h3" | "li" | "blockquote" | "br"
            )
            && !text.is_empty()
        {
            text.push_str("\n\n");
        }
        if node.is_text()
            && let Some(value) = node.text()
        {
            let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
            if !normalized.is_empty() {
                if !text.ends_with('\n') && !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&normalized);
            }
        }
    }
    Ok(text)
}
