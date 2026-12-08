//! Local file previews within an editor tab.
mod documents;

use std::{path::Path, process::Command, time::Duration};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    peniko::Image,
    reactive::{
        RwSignal, Scope, SignalGet, SignalTrack, SignalUpdate, SignalWith,
        create_effect, create_memo, create_rw_signal,
    },
    style::TextOverflow,
    views::{Decorators, dyn_container, label, stack},
};
use sparrow_core::buffer::rope_text::RopeText;

use crate::{
    config::color::SparrowColor,
    editor::EditorData,
    widgets::{
        ButtonKind, M3Button,
        file_picker::preview::{Media, render_media, run_preview_command},
        image_preview::{decode_raster, next_zoom, zoomable_image},
        m3_from_config, sparrow_scroll,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Image,
    Audio,
    Video,
    Pdf,
    Epub,
    Document,
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(crate) fn is_svg(path: &Path) -> bool {
    extension(path) == "svg"
}

pub(crate) fn kind(path: &Path) -> Option<Kind> {
    Some(match extension(path).as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "ico" | "gif" | "bmp" | "tif" | "tiff"
        | "avif" | "heic" | "heif" | "jxl" | "psd" => Kind::Image,
        "mp3" | "wav" | "ogg" | "oga" | "opus" | "flac" | "aac" | "m4a" | "aif"
        | "aiff" | "wma" | "mid" | "midi" => Kind::Audio,
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "mpeg" | "mpg" | "ogv"
        | "wmv" | "3gp" | "flv" | "m2ts" | "mts" => Kind::Video,
        "pdf" => Kind::Pdf,
        "epub" => Kind::Epub,
        "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx"
        | "odp" | "pages" | "numbers" | "key" | "xps" => Kind::Document,
        _ => return None,
    })
}

#[derive(Clone)]
enum Page {
    Image(Image),
    Text(String),
    Message(String),
}

fn render_image(path: &Path) -> Result<Image, String> {
    decode_raster(path).or_else(|_| render_media(path, 0, Media::Video))
}

fn audio_waveform(path: &Path) -> Result<Image, String> {
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let image = temp.path().join("waveform.png");
    run_preview_command(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-t",
                "60",
                "-i",
            ])
            .arg(path)
            .args([
                "-filter_complex",
                "showwavespic=s=1000x200:colors=0x538CF4",
                "-frames:v",
                "1",
                "-threads",
                "1",
            ])
            .arg(&image),
        Duration::from_secs(10),
    )?;
    decode_raster(&image)
}

fn load(path: &Path, kind: Kind, index: u32) -> Result<Page, String> {
    match kind {
        Kind::Image => render_image(path).map(Page::Image),
        Kind::Audio => audio_waveform(path).map(Page::Image),
        Kind::Video => render_media(path, index, Media::Video).map(Page::Image),
        Kind::Pdf => render_media(path, index, Media::Pdf).map(Page::Image),
        Kind::Epub => documents::epub_chapter(path, index).map(Page::Text),
        Kind::Document => documents::office_page(path, index).map(Page::Image),
    }
}

pub(crate) fn view(editor: RwSignal<EditorData>) -> impl View {
    let config = editor.get_untracked().common.config;
    let local = editor.get_untracked().common.workspace.kind.is_local();
    let scope = Scope::current();
    let path = create_memo(move |_| {
        editor.get().doc_signal().get().content.with(|content| {
            content
                .path()
                .filter(|path| is_svg(path) || kind(path).is_some())
                .cloned()
        })
    });
    let svg_source = create_memo(move |_| {
        if !path.with(|path| path.as_deref().is_some_and(is_svg)) {
            return None;
        }
        let doc = editor.get().doc_signal().get();
        doc.buffer
            .with(|buffer| (buffer.len() <= 1_048_576).then(|| buffer.to_string()))
    });
    let svg_markup = create_memo(move |_| {
        if !crate::markdown_preview::has_side_preview(&editor.get()) {
            return Ok(String::new());
        }
        svg_source.with(|source| {
            let source =
                source.as_ref().ok_or("SVG preview is limited to 1 MiB.")?;
            if resvg::usvg::Tree::from_str(source, &resvg::usvg::Options::default())
                .is_err()
            {
                return Err("Enter valid SVG markup to see a preview.");
            }
            Ok(source.clone())
        })
    });
    let current_kind =
        create_memo(move |_| path.with(|path| path.as_deref().and_then(kind)));
    let index = create_rw_signal(0_u32);
    let zoom = create_rw_signal(1.0);
    let revision = create_rw_signal(0_u64);
    let result = create_rw_signal(Page::Message(String::new()));
    let status = create_rw_signal(String::new());
    let playback =
        std::rc::Rc::new(std::cell::RefCell::new(None::<std::process::Child>));
    let stop = {
        let playback = playback.clone();
        move || {
            if let Some(mut player) = playback.borrow_mut().take() {
                let _ = player.kill();
                let _ = player.wait();
            }
        }
    };
    let on_change = stop.clone();
    create_effect(move |_| {
        path.track();
        on_change();
        index.set(0);
        zoom.set(1.0);
        status.set(String::new());
    });
    let ticket = create_rw_signal(0_u64);
    create_effect(move |_| {
        let path = path.get();
        let index = index.get();
        revision.track();
        let generation = ticket.get_untracked().wrapping_add(1);
        ticket.set(generation);
        let Some((path, kind)) =
            path.and_then(|path| kind(&path).map(|kind| (path, kind)))
        else {
            return;
        };
        if !local {
            result.set(Page::Message("Media preview requires a local file.".into()));
            return;
        }
        result.set(Page::Message("Loading preview…".into()));
        let ready = create_ext_action(scope, move |page| {
            if ticket.try_get_untracked() == Some(generation) {
                result.set(page);
            }
        });
        std::thread::spawn(move || {
            ready(load(&path, kind, index).unwrap_or_else(Page::Message));
        });
    });
    let button = move |title: &'static str| {
        M3Button::new(move || title)
            .kind(ButtonKind::Outlined)
            .colors(move || m3_from_config(config))
            .into_view()
            .style(|s| s.height(26).padding_horiz(8).flex_shrink(0.0_f32))
    };
    let paged = move || {
        matches!(
            current_kind.get(),
            Some(Kind::Pdf | Kind::Epub | Kind::Video | Kind::Document)
        )
    };
    let playable = move || {
        local && matches!(current_kind.get(), Some(Kind::Audio | Kind::Video))
    };
    let start_playback = stop.clone();
    let stop_playback = stop.clone();
    let previous = button("Previous")
        .on_click_stop(move |_| index.update(|n| *n = n.saturating_sub(1)))
        .disabled(move || index.get() == 0);
    let next = button("Next").on_click_stop(move |_| {
        index.update(|n| *n = n.saturating_add(1));
    });
    let open = button("Open externally").on_click_stop(move |_| {
        if let Some(path) = path.get_untracked()
            && let Err(error) = open::that_detached(path)
        {
            status.set(format!("Could not open file. {error}"));
        }
    });
    let play = button("Play").on_click_stop(move |_| {
        let Some(path) = path.get_untracked() else {
            return;
        };
        start_playback();
        let mut command = Command::new("ffplay");
        command.args([
            "-loglevel",
            "error",
            "-autoexit",
            "-protocol_whitelist",
            "file,pipe",
        ]);
        if current_kind.get_untracked() == Some(Kind::Audio) {
            command.arg("-nodisp");
        } else {
            command.args(["-ss", &index.get_untracked().to_string()]);
        }
        match command
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => {
                playback.replace(Some(child));
                status.set(String::new());
            }
            Err(error) => status.set(format!("Could not start ffplay. {error}")),
        }
    });
    let controls = stack((
        stack((
            previous,
            label(move || match current_kind.get() {
                Some(Kind::Video) => format!("{} s", index.get()),
                Some(Kind::Epub) => format!("Chapter {}", index.get() + 1),
                _ => format!("Page {}", index.get() + 1),
            }),
            next,
        ))
        .style(move |s| s.gap(6).items_center().apply_if(!paged(), |s| s.hide())),
        stack((play, button("Stop").on_click_stop(move |_| stop_playback())))
            .style(move |s| s.gap(6).apply_if(!playable(), |s| s.hide())),
        stack((
            button("Zoom out").on_click_stop(move |_| {
                zoom.update(|value| *value = next_zoom(*value, false))
            }),
            button("Fit").on_click_stop(move |_| zoom.set(1.0)),
            button("Zoom in").on_click_stop(move |_| {
                zoom.update(|value| *value = next_zoom(*value, true))
            }),
        ))
        .style(move |s| {
            s.gap(6)
                .apply_if(!result.with(|page| matches!(page, Page::Image(_))), |s| {
                    s.hide()
                })
        }),
        button("Reload").on_click_stop(move |_| {
            revision.update(|value| *value = value.wrapping_add(1))
        }),
        open,
    ))
    .style(move |s| {
        s.width_full()
            .padding(8)
            .gap(6)
            .items_center()
            .flex_wrap(floem::taffy::FlexWrap::Wrap)
            .apply_if(current_kind.get().is_none() || !local, |s| s.hide())
    });
    let page = dyn_container(
        move || result.get(),
        move |page| match page {
            Page::Image(image) => zoomable_image(image, zoom).into_any(),
            Page::Text(text) => {
                sparrow_scroll(label(move || text.clone()).style(|s| {
                    s.width_full()
                        .text_overflow(TextOverflow::Wrap)
                        .selectable(true)
                        .padding(20)
                        .line_height(1.55)
                }))
                .style(|s| s.size_full())
                .into_any()
            }
            Page::Message(message) => label(move || message.clone())
                .style(|s| {
                    s.width_full().padding(20).text_overflow(TextOverflow::Wrap)
                })
                .into_any(),
        },
    )
    .style(move |s| {
        s.absolute()
            .size_full()
            .apply_if(current_kind.get().is_none(), |s| s.hide())
    });
    let vector = stack((
        floem::views::svg(move || svg_markup.get().unwrap_or_default()).style(
            move |s| {
                s.absolute()
                    .size_full()
                    .padding(18)
                    .set_style_value(
                        floem::style::TextColor,
                        floem::style::StyleValue::Val(None),
                    )
                    .apply_if(svg_markup.with(Result::is_err), |s| s.hide())
            },
        ),
        label(move || {
            svg_markup.with(|rendered| {
                rendered.as_ref().err().copied().unwrap_or_default()
            })
        })
        .style(move |s| {
            s.padding(16)
                .text_overflow(TextOverflow::Wrap)
                .apply_if(svg_markup.with(Result::is_ok), |s| s.hide())
        }),
    ))
    .style(move |s| {
        s.absolute()
            .size_full()
            .items_center()
            .justify_center()
            .apply_if(
                !path.with(|path| path.as_deref().is_some_and(is_svg)),
                |s| s.hide(),
            )
    });

    stack((
        controls,
        stack((page, vector)).style(|s| {
            s.width_full()
                .min_height(0)
                .flex_grow(1.0_f32)
                .flex_basis(0)
        }),
        label(move || status.get()).style(move |s| {
            s.padding(8)
                .width_full()
                .text_overflow(TextOverflow::Wrap)
                .apply_if(status.with(String::is_empty), |s| s.hide())
        }),
    ))
    .style(move |s| {
        s.height_full()
            .min_width(0)
            .flex_basis(0)
            .flex_grow(1.0_f32)
            .flex_col()
            .border_left(1)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    })
    .on_cleanup(stop)
}
