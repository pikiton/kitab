// SPDX-License-Identifier: AGPL-3.0-or-later

//! Link-driven preview using the same readers as ordinary tabs.
use super::{Workspace, icon_button};
use crate::engine::DocEngine;
use crate::{i18n::tr, reader::Reader, style::Style, tooltip::Tip};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A read-only rendered copy held for the lifetime of its tab.
pub(super) struct Artifact {
    pub original: PathBuf,
    _directory: tempfile::TempDir,
}

#[derive(Clone, Copy)]
enum Handler {
    Native,
    Image,
    Office,
    Spreadsheet,
}

fn handler(path: &Path) -> Handler {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "doc" | "docx" | "odt" | "rtf" | "html" | "htm" | "svg" => Handler::Office,
        "xls" | "xlsx" | "ods" => Handler::Spreadsheet,
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "webp" => Handler::Image,
        _ => Handler::Native,
    }
}

fn convert(
    path: PathBuf,
    kind: Handler,
    engine: Arc<dyn DocEngine>,
) -> Result<(PathBuf, Artifact), String> {
    let dir = tempfile::Builder::new()
        .prefix("kitab-preview-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let output = dir
        .path()
        .join(path.file_name().ok_or("Invalid file name")?)
        .with_extension("pdf");
    match kind {
        Handler::Image => {
            engine.images_to_pdf(std::slice::from_ref(&path), &output)?;
        }
        Handler::Office | Handler::Spreadsheet => {
            let profile = url::Url::from_directory_path(dir.path().join("profile"))
                .map_err(|_| "Invalid temporary folder")?;
            let program = std::env::var_os("ProgramFiles")
                .map(PathBuf::from)
                .map(|p| p.join("LibreOffice/program/soffice.exe"))
                .filter(|p| p.is_file())
                .unwrap_or_else(|| PathBuf::from("soffice"));
            let mut cmd = std::process::Command::new(program);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            cmd.arg(format!("-env:UserInstallation={profile}")).args([
                "--headless",
                "--nologo",
                "--nodefault",
                "--norestore",
                "--convert-to",
            ]);
            let filter = if matches!(kind, Handler::Spreadsheet) {
                r#"pdf:calc_pdf_Export:{"SinglePageSheets":{"type":"boolean","value":"true"}}"#
            } else {
                "pdf"
            };
            cmd.arg(filter).arg("--outdir").arg(dir.path()).arg(&path);
            let result = cmd.output().map_err(|e| format!("LibreOffice: {e}"))?;
            if !result.status.success() || !output.is_file() {
                return Err(String::from_utf8_lossy(&result.stderr).into_owned());
            }
        }
        Handler::Native => return Err("No conversion needed".into()),
    }
    Ok((
        output,
        Artifact {
            original: path,
            _directory: dir,
        },
    ))
}

impl Workspace {
    pub(super) fn preview_link_file(
        &mut self,
        path: PathBuf,
        fragment: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tools.preview_request += 1;
        let serial = self.tools.preview_request;
        if let Some(existing) = self
            .tools
            .preview_artifacts
            .iter()
            .find_map(|(p, a)| (a.original == path).then(|| p.clone()))
        {
            self.show_preview_reader(existing, fragment, window, cx);
            return;
        }
        let kind = handler(&path);
        if matches!(kind, Handler::Native) {
            self.show_preview_reader(path, fragment, window, cx);
            return;
        }
        let engine = self.engine.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move { convert(path, kind, engine) })
                .await;
            let _ = this.update_in(cx, |ws, window, cx| {
                if serial != ws.tools.preview_request {
                    return;
                }
                match result {
                    Ok((path, artifact)) => {
                        ws.tools.preview_artifacts.insert(path.clone(), artifact);
                        ws.show_preview_reader(path, fragment, window, cx);
                    }
                    Err(e) => ws.toast(
                        format!("{}: {e}", tr("Could not preview file")),
                        true,
                        None,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    fn show_preview_reader(
        &mut self,
        path: PathBuf,
        fragment: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Do not activate a new tab, as that would change the main reader's focus.
        self.insert_tab(path.clone(), None, false, window, cx);
        let Some(reader) = self.tabs.iter().find(|t| t.read(cx).path == path).cloned() else {
            return;
        };
        if self.active_reader() == Some(&reader) {
            if let Some(fragment) = fragment {
                reader.update(cx, |r, cx| r.show_fragment(fragment, cx));
            }
            return;
        }
        if !self.tools.preview {
            self.tools.preview_tabs.clear();
            self.tools.preview_history.clear();
            self.tools.preview_history_pos = 0;
        }
        self.tools.preview = true;
        self.tools.preview_collapsed = false;
        self.tools.preview_expanded = false;
        if !self.tools.preview_tabs.contains(&reader) {
            self.tools.preview_tabs.push(reader.clone());
        }
        self.record_preview(&reader);
        self.tools.split = Some(reader.clone());
        if let Some(fragment) = fragment {
            reader.update(cx, |r, cx| r.show_fragment(fragment, cx));
        }
        self.watch_active(cx);
        cx.notify();
    }

    /// Record a visit, keeping the forward history only until another link is chosen.
    fn record_preview(&mut self, reader: &Entity<Reader>) {
        let history = &mut self.tools.preview_history;
        let position = &mut self.tools.preview_history_pos;
        if history.get(*position) == Some(reader) {
            return;
        }
        history.truncate(position.saturating_add(1));
        history.push(reader.clone());
        if history.len() > 64 {
            history.remove(0);
        }
        *position = history.len() - 1;
    }

    fn select_preview(&mut self, reader: Entity<Reader>, cx: &mut Context<Self>) {
        if self.tabs.contains(&reader) && self.active_reader() != Some(&reader) {
            self.record_preview(&reader);
            self.tools.split = Some(reader);
            self.watch_active(cx);
            cx.notify();
        }
    }

    fn step_preview(&mut self, forward: bool, cx: &mut Context<Self>) {
        let mut cursor = self.tools.preview_history_pos;
        loop {
            let next = if forward {
                cursor.checked_add(1)
            } else {
                cursor.checked_sub(1)
            };
            let Some(next) = next else {
                return;
            };
            let Some(reader) = self.tools.preview_history.get(next).cloned() else {
                return;
            };
            cursor = next;
            if self.tabs.contains(&reader) && self.active_reader() != Some(&reader) {
                self.tools.preview_history_pos = next;
                self.tools.split = Some(reader);
                self.watch_active(cx);
                cx.notify();
                return;
            }
        }
    }

    pub(super) fn right_preview(
        &mut self,
        reader: Entity<Reader>,
        st: &Style,
        win_w: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tools.preview_tabs.retain(|t| self.tabs.contains(t));
        let collapsed = self.tools.preview_collapsed;
        let expanded = self.tools.preview_expanded;
        let width = if collapsed {
            40.0
        } else if expanded {
            win_w * 0.66
        } else {
            st.preview_width.min(win_w * 0.66)
        };
        let doc = reader.read(cx);
        let source = self
            .tools
            .preview_artifacts
            .get(&doc.path)
            .map(|a| &a.original)
            .unwrap_or(&doc.path);
        let title = source
            .file_name()
            .map(|n| gpui::SharedString::from(n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| doc.title());
        let sheets: Vec<_> = if matches!(handler(source), Handler::Spreadsheet) {
            doc.outline()
                .iter()
                .filter_map(|item| Some((item.title.clone(), item.page?)))
                .collect()
        } else {
            Vec::new()
        };
        let current_page = doc.current_page();
        let sheet_row = (!sheets.is_empty()).then(|| {
            div()
                .id("preview-sheets")
                .flex()
                .items_center()
                .gap(px(4.0))
                .overflow_x_scroll()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(st.c(|c| c.muted))
                        .child(tr("Sheets")),
                )
                .children(sheets.into_iter().enumerate().map(|(i, (name, page))| {
                    let reader = reader.clone();
                    div()
                        .id(("preview-sheet", i))
                        .flex_none()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .max_w(px(174.0))
                        .truncate()
                        .text_size(px(12.0))
                        .cursor_pointer()
                        .when(page as usize == current_page, |d| {
                            d.bg(st.selected_bg()).text_color(st.c(|c| c.accent))
                        })
                        .hover(|d| d.bg(st.hover_bg()))
                        .child(name)
                        .on_click(move |_, _, cx| reader.update(cx, |r, cx| r.jump_to(page, cx)))
                }))
                .into_any_element()
        });
        let activate = reader.clone();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(
                icon_button("preview-back", "arrow-left", false, st)
                    .tip(tr("Previous preview"))
                    .on_click(cx.listener(|ws, _, _, cx| ws.step_preview(false, cx))),
            )
            .child(
                icon_button("preview-forward", "arrow-right", false, st)
                    .tip(tr("Next preview"))
                    .on_click(cx.listener(|ws, _, _, cx| ws.step_preview(true, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.0))
                    .child(title),
            )
            .child(
                icon_button("preview-open", "external", false, st)
                    .tip(tr("Open in tab"))
                    .on_click(cx.listener(move |ws, _, window, cx| {
                        if let Some(i) = ws.tabs.iter().position(|t| *t == activate) {
                            ws.activate(i, window, cx);
                        }
                    })),
            )
            .child(
                icon_button(
                    "preview-expand",
                    if expanded { "collapse" } else { "expand" },
                    expanded,
                    st,
                )
                .tip(tr("Resize preview"))
                .on_click(cx.listener(|ws, _, _, cx| {
                    ws.tools.preview_expanded = !ws.tools.preview_expanded;
                    cx.notify();
                })),
            )
            .child(
                icon_button("preview-collapse", "sidebar", false, st)
                    .tip(tr("Collapse preview"))
                    .on_click(cx.listener(|ws, _, _, cx| {
                        ws.tools.preview_collapsed = true;
                        cx.notify();
                    })),
            )
            .child(
                icon_button("preview-close", "close", false, st)
                    .tip(tr("Close preview"))
                    .on_click(cx.listener(|ws, _, _, cx| ws.close_split(cx))),
            );
        let tabs = div()
            .id("preview-tabs")
            .flex()
            .gap(px(4.0))
            .overflow_x_scroll()
            .children(self.tools.preview_tabs.iter().enumerate().map(|(i, tab)| {
                let selected = *tab == reader;
                let title = tab.read(cx).title();
                let tab = tab.clone();
                div()
                    .id(("preview-tab", i))
                    .flex_none()
                    .max_w(px(174.0))
                    .truncate()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .text_size(px(12.0))
                    .when(selected, |d| {
                        d.bg(st.c(|c| c.raised)).text_color(st.c(|c| c.accent))
                    })
                    .hover(|d| d.bg(st.hover_bg()))
                    .cursor_pointer()
                    .child(title)
                    .on_click(cx.listener(move |ws, _, _, cx| ws.select_preview(tab.clone(), cx)))
            }));
        div()
            .flex()
            .flex_none()
            .w(px(width))
            .h_full()
            .border_l_1()
            .border_color(st.c(|c| c.line))
            .when(!collapsed, |d| {
                d.child(
                    div()
                        .id("preview-resize")
                        .w(px(6.0))
                        .h_full()
                        .flex_none()
                        .cursor(gpui::CursorStyle::ResizeColumn)
                        .hover(|d| d.bg(st.c(|c| c.accent)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|ws, _, _, cx| {
                                ws.tools.preview_drag = true;
                                ws.tools.preview_expanded = false;
                                cx.stop_propagation();
                            }),
                        ),
                )
            })
            .child(if collapsed {
                div()
                    .flex_col()
                    .flex()
                    .child(
                        icon_button("preview-restore", "sidebar", true, st)
                            .tip(tr("Restore preview"))
                            .on_click(cx.listener(|ws, _, _, cx| {
                                ws.tools.preview_collapsed = false;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .child(
                        div()
                            .flex_none()
                            .px(px(4.0))
                            .py(px(3.0))
                            .border_b_1()
                            .border_color(st.c(|c| c.line))
                            .child(controls)
                            .child(tabs)
                            .children(sheet_row),
                    )
                    .child(div().flex_1().min_h_0().min_w_0().child(reader))
                    .into_any_element()
            })
            .into_any_element()
    }

    pub(super) fn resize_right_preview(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tools.preview_drag {
            if !event.dragging() {
                self.finish_preview_resize(cx);
                return;
            }
            let width =
                (f32::from(window.viewport_size().width - event.position.x)).clamp(220.0, 1600.0);
            cx.global_mut::<Style>().preview_width = width;
            cx.notify();
        }
    }

    pub(super) fn finish_preview_resize(&mut self, cx: &mut Context<Self>) {
        if self.tools.preview_drag {
            self.tools.preview_drag = false;
            self.change_style(&|_| {}, cx);
        }
    }
}
