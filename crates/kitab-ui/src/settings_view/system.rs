// SPDX-License-Identifier: AGPL-3.0-or-later

//! Settings › File types, Advanced and About (DESIGN.md § Settings modal).
//! What they show is loaded off the UI thread by the workspace
//! (`shell/system.rs`) into [`SystemInfo`].

use super::{Click, change, group, icon_row, switch};
use crate::shell::Workspace;
use crate::style::Style;
use crate::tooltip::Tip;
use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, WeakEntity, div, prelude::FluentBuilder, px,
};
use kitab_os::assoc::{FILE_TYPES, TypeStatus};
use kitab_os::update::{REPO, Release};

/// What File types, Advanced and About show, kept by the workspace.
#[derive(Default)]
pub struct SystemInfo {
    /// Per FILE_TYPES entry; loaded when File types opens.
    pub types: Option<Vec<TypeStatus>>,
    /// The library database's size; loaded when Advanced opens.
    pub db_size: Option<u64>,
    /// Watched folders; loaded when Library opens.
    pub watched: Option<Vec<std::path::PathBuf>>,
    /// Certificates trusted for signatures; loaded when Signing opens.
    pub trusted: Option<Vec<crate::engine::TrustedCert>>,
    pub update: UpdateState,
    /// The update dialog is open.
    pub update_open: bool,
    pub update_serial: u64,
    /// Clear reading history is waiting for its confirmation.
    pub confirm_clear: bool,
    /// Removing this watched folder is waiting for its confirmation.
    pub confirm_unwatch: Option<std::path::PathBuf>,
    /// Restore default settings is waiting for its confirmation.
    pub confirm_reset: bool,
    /// A backup being written or read (GitHub #40).
    pub backup_busy: bool,
    /// A restore is ready and happens at the next start.
    pub restore_ready: Option<crate::library::RestoreInfo>,
    /// The `kitab` command in terminals; loaded when Advanced opens.
    pub cli: Option<CliStatus>,
}

/// Where the `kitab` command stands (Settings › Advanced › Command line).
#[derive(Debug, Clone, Copy, Default)]
pub struct CliStatus {
    /// This install has the command (Windows: bin\kitab.exe next to Kitab).
    pub available: bool,
    /// A terminal finds it through Kitab's entry (`kitab_os::cli_path`).
    pub on_path: bool,
}

/// Where the update check stands.
#[derive(Debug, Clone, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    /// Install was pressed: downloading and checking it.
    Downloading(Release),
    /// Downloaded and checked: it goes in when Kitab quits (or Restart now).
    Ready(Release),
    Failed(String),
}

impl UpdateState {
    /// The newer release, while there is one to show.
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Available(r) | Self::Downloading(r) | Self::Ready(r) => Some(r),
            _ => None,
        }
    }
}

/// A format's icon, the same as its tab's.
fn type_icon(t: &kitab_os::assoc::FileType) -> &'static str {
    let ext = t.extensions.first().copied().unwrap_or("pdf");
    crate::shell::format_icon(std::path::Path::new(&format!("x.{ext}")))
}

/// Element ids for each file type's row button.
const TYPE_IDS: [&str; 8] = [
    "type-0", "type-1", "type-2", "type-3", "type-4", "type-5", "type-6", "type-7",
];

/// A secondary button for a well row ("Make default…", "Clear").
fn button(id: &'static str, label: &str, danger: bool, st: &Style, on_click: Click) -> AnyElement {
    crate::kbd::stop_solid(div().id(id), st)
        .flex_none()
        .h(px(28.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .rounded(px(7.0))
        .bg(st.c(|c| c.raised))
        .shadow(st.elev())
        .text_size(px(12.5))
        .text_color(if danger {
            st.c(|c| c.bad)
        } else {
            st.c(|c| c.text)
        })
        .cursor_pointer()
        .hover(|b| b.bg(st.raised_hover()))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label.to_string())
        .into_any_element()
}

/// Run `f` on the workspace from a click.
fn act(ws: &WeakEntity<Workspace>, f: fn(&mut Workspace, &mut gpui::Context<Workspace>)) -> Click {
    let ws = ws.clone();
    Box::new(move |_, cx| {
        let _ = ws.update(cx, f);
    })
}

/// [`act`] for what needs the window too.
fn act_window(
    ws: &WeakEntity<Workspace>,
    f: fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>),
) -> Click {
    let ws = ws.clone();
    Box::new(move |window, cx| {
        let _ = ws.update(cx, |ws, cx| f(ws, window, cx));
    })
}

/// A small status label at the end of a row.
fn status(text: &str, on: bool, st: &Style) -> AnyElement {
    div()
        .flex_none()
        .px(px(8.0))
        .h(px(22.0))
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(11.5))
        .when(on, |d| {
            d.text_color(st.c(|c| c.accent))
                .border_1()
                .border_color(st.c(|c| c.accent))
        })
        .when(!on, |d| d.text_color(st.c(|c| c.faint)))
        .child(text.to_string())
        .into_any_element()
}

fn rows(items: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(items)
        .into_any_element()
}

// ── Shortcuts ──

/// Settings › Shortcuts' first row: keymap.json.
pub(super) fn keymap_row(ws: &WeakEntity<Workspace>, st: &Style) -> AnyElement {
    icon_row(
        Some("keyboard"),
        crate::i18n::tr("Your own keys"),
        crate::i18n::tr(
            "keymap.json adds to these keys or changes them. Save it and come back to Kitab; it applies at once. The palette (Ctrl+K) shows the keys in force.",
        ),
        button(
            "keymap-edit",
            crate::i18n::tr("Edit keymap.json"),
            false,
            st,
            act(ws, |ws, cx| ws.edit_keymap(cx)),
        ),
        st,
    )
}

// ── File types ───────────────────────────────────────────────────────────

pub(super) fn file_types(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    // Flatpak and the Microsoft Store register Kitab's file types (and, on
    // Windows, its thumbnails) themselves when they install it.
    if let Some(by) = kitab_os::update::managed_by() {
        let store = by != "Flatpak";
        let (title, about) = if store {
            (
                "The Microsoft Store set up Kitab's file types",
                "Explorer shows page thumbnails drawn by Kitab. To open PDFs and ebooks in Kitab by default, pick it in Default apps, or with Open with in File Explorer.",
            )
        } else {
            (
                "Flatpak set up Kitab's file types",
                "To open PDFs and ebooks in Kitab by default, choose it in your system's Default Applications settings, or with Open With in your file manager.",
            )
        };
        let control = if store {
            button(
                "assoc-apps",
                crate::i18n::tr("Open Default apps"),
                false,
                st,
                act(ws, |ws, cx| ws.open_default_apps(cx)),
            )
        } else {
            div().into_any_element()
        };
        return div()
            .flex()
            .flex_col()
            .child(group(
                "Default app",
                None,
                rows(vec![icon_row(Some("file"), title, about, control, st)]),
                st,
            ))
            .into_any_element();
    }
    let windows = cfg!(windows);
    let mut list = Vec::new();
    for (i, t) in FILE_TYPES.iter().enumerate() {
        let s = info.types.as_ref().and_then(|v| v.get(i)).copied();
        let exts = t
            .extensions
            .iter()
            .map(|e| format!(".{e}"))
            .collect::<Vec<_>>()
            .join("  ");
        // A type that isn't set up gets its own Set up; one set up but owned
        // by another app gets Make default (Windows asks in Default apps).
        let set_up: Click = {
            let ws = ws.clone();
            Box::new(move |_, cx| {
                let _ = ws.update(cx, |ws, cx| ws.set_up_type(i, cx));
            })
        };
        let control = match s {
            None => status("…", false, st),
            Some(s) if s.default == Some(true) => status("Default", true, st),
            Some(s) if !s.registered => {
                button(TYPE_IDS[i % TYPE_IDS.len()], "Set up", false, st, set_up)
            }
            Some(s) if s.default.is_none() => status("Set up", false, st),
            Some(_) => div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(status("Another app", false, st))
                .child(button(
                    TYPE_IDS[i % TYPE_IDS.len()],
                    "Make default",
                    false,
                    st,
                    set_up,
                ))
                .into_any_element(),
        };
        list.push(icon_row(
            Some(type_icon(t)),
            t.description,
            &exts,
            control,
            st,
        ));
    }
    let defaults = !kitab_os::assoc::DEFAULTS_PAGE.is_empty();
    let actions = div()
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .child(button(
            "assoc-default",
            crate::i18n::tr("Set up all…"),
            false,
            st,
            act(ws, |ws, cx| ws.make_default(cx)),
        ))
        .when(defaults, |d| {
            d.child(button(
                "assoc-apps",
                crate::i18n::tr("Open Default apps"),
                false,
                st,
                act(ws, |ws, cx| ws.open_default_apps(cx)),
            ))
        })
        .child(button(
            "assoc-refresh",
            crate::i18n::tr("Refresh"),
            false,
            st,
            act(ws, |ws, cx| {
                ws.load_system_info(super::Section::FileTypes, cx)
            }),
        ));
    let note = if windows {
        "Kitab opens these files when you double-click them. Set up registers a type for your account (Set up all does every one); Windows then asks you to pick Kitab in Default apps."
    } else if cfg!(target_os = "macos") {
        "Kitab opens these files when you double-click them. Set up makes Kitab the default app for that type in Finder; Set up all does every one but plain text."
    } else {
        "Kitab opens these files when you double-click them. Set up adds Kitab to your apps if it isn't there and makes it the default for that type; Set up all does every one but plain text."
    };
    let thumbs = info.types.as_ref().map(|v| v.iter().any(|s| s.thumbnails));
    let mut col = div().flex().flex_col().gap(px(28.0)).child(group(
        "Default app",
        Some(note),
        rows({
            list.push(actions.into_any_element());
            list
        }),
        st,
    ));
    // macOS has no Quick Look extension yet, so no thumbnails there.
    if !cfg!(target_os = "macos") {
        let (about, label) = if windows {
            (
                "Page previews of PDFs, books and Markdown in File Explorer, drawn by Kitab. Make default turns them on.",
                "File Explorer thumbnails",
            )
        } else {
            (
                "Page previews of PDFs, books and Markdown in your file manager, drawn by Kitab. Set up turns them on.",
                "File manager thumbnails",
            )
        };
        col = col.child(group(
            "Thumbnails",
            Some(about),
            icon_row(
                Some("image"),
                label,
                "",
                match thumbs {
                    None => status("…", false, st),
                    Some(true) => status("On", true, st),
                    Some(false) => status("Off", false, st),
                },
                st,
            ),
            st,
        ));
    }
    col = col.child(right_click_tools(ws, st));
    col.child(group(
        "Stop using Kitab for these files",
        None,
        icon_row(
            Some("trash"),
            "Remove Kitab's file types",
            if cfg!(target_os = "macos") {
                "Hands PDFs, EPUBs and text back to Preview, Books and TextEdit. Your files are not touched."
            } else {
                "Takes Kitab off the Open with lists and stops its thumbnails, for your account. Your files are not touched."
            },
            button(
                "assoc-remove",
                crate::i18n::tr("Remove"),
                true,
                st,
                act(ws, |ws, cx| ws.unregister_types(cx)),
            ),
            st,
        ),
        st,
    ))
    .into_any_element()
}

/// Settings › File types › Right-click tools: Kitab's tools in the file
/// manager's menu, or (Store build, Flatpak) a note that the package has them.
fn right_click_tools(ws: &WeakEntity<Workspace>, st: &Style) -> AnyElement {
    let windows = cfg!(windows);
    let about = if windows {
        "Right-click PDFs or pictures in File Explorer: Combine into one PDF, Make a PDF from pictures, Make a smaller copy, Export as Markdown or text. Kitab opens the tool with the files filled in."
    } else if cfg!(target_os = "macos") {
        "Right-click PDFs or pictures in Finder, under Quick Actions: Combine into one PDF, Make a PDF from pictures, Make a smaller copy, Export as Markdown or text."
    } else {
        "Right-click PDFs or pictures in Files, Dolphin, Nemo or Thunar: Combine into one PDF, Make a PDF from pictures, Make a smaller copy, Export as Markdown or text."
    };
    let control = if kitab_os::context_menu::manages_menu() {
        let on = st
            .context_menu
            .unwrap_or_else(kitab_os::context_menu::default_on);
        let ws = ws.clone();
        super::switch(
            "right-click-tools",
            on,
            st,
            Box::new(move |_, cx| {
                let _ = ws.update(cx, |ws, cx| ws.set_right_click_tools(!on, cx));
            }),
        )
    } else {
        status("On", true, st)
    };
    let label = if windows {
        "In File Explorer's right-click menu"
    } else if cfg!(target_os = "macos") {
        "In Finder's Quick Actions"
    } else {
        "In your file manager's right-click menu"
    };
    group(
        "Right-click tools",
        Some(about),
        icon_row(Some("pages"), label, "", control, st),
        st,
    )
}

// ── Advanced ─────────────────────────────────────────────────────────────

// ── Library ──────────────────────────────────────────────────────────────

const WATCH_IDS: [&str; 10] = [
    "watch-0", "watch-1", "watch-2", "watch-3", "watch-4", "watch-5", "watch-6", "watch-7",
    "watch-8", "watch-9",
];

pub(super) fn library(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    let mut list = Vec::new();
    match info.watched.as_deref() {
        None => list.push(icon_row(Some("folder-open"), crate::i18n::tr("Loading…"), "", status("…", false, st), st)),
        Some([]) => list.push(icon_row(
            Some("folder-open"),
            crate::i18n::tr("No watched folders"),
            crate::i18n::tr("Documents in a watched folder (and the folders inside it) join your library without being opened: they show in Home › All and can go in collections. Search covers each one after it has been opened once."),
            div().into_any_element(),
            st,
        )),
        Some(folders) => {
            for (i, f) in folders.iter().enumerate() {
                let path = f.clone();
                let asking = info.confirm_unwatch.as_ref() == Some(f);
                let ask: Click = {
                    let (ws, path) = (ws.clone(), path.clone());
                    Box::new(move |_, cx| {
                        let path = path.clone();
                        let _ = ws.update(cx, move |ws, cx| ws.ask_unwatch(Some(path), cx));
                    })
                };
                let cancel: Click = {
                    let ws = ws.clone();
                    Box::new(move |_, cx| {
                        let _ = ws.update(cx, |ws, cx| ws.ask_unwatch(None, cx));
                    })
                };
                let remove: Click = {
                    let (ws, path) = (ws.clone(), path.clone());
                    Box::new(move |_, cx| {
                        let path = path.clone();
                        let _ = ws.update(cx, move |ws, cx| ws.unwatch_folder(path, cx));
                    })
                };
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| f.display().to_string());
                if asking {
                    // Asked first: say what leaves and what stays.
                    list.push(icon_row(
                        Some("folder-open"),
                        &format!("Stop watching {name}?"),
                        "Documents found only in this folder leave your library. Ones you've opened, favourites and documents in a collection stay. Nothing on disk is touched.",
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(button("watch-cancel", crate::i18n::tr("Cancel"), false, st, cancel))
                            .child(button("watch-confirm", crate::i18n::tr("Remove"), true, st, remove))
                            .into_any_element(),
                        st,
                    ));
                } else {
                    list.push(icon_row(
                        Some("folder-open"),
                        &name,
                        &f.display().to_string(),
                        button(WATCH_IDS[i % WATCH_IDS.len()], "Remove…", false, st, ask),
                        st,
                    ));
                }
            }
        }
    }
    list.push(
        div()
            .flex()
            .gap(px(8.0))
            .child(button(
                "watch-add",
                crate::i18n::tr("Add folder…"),
                false,
                st,
                act(ws, |ws, cx| ws.watch_folder(cx)),
            ))
            .child(button(
                "watch-scan",
                crate::i18n::tr("Look again now"),
                false,
                st,
                act(ws, |ws, cx| ws.scan_watched_then(true, cx)),
            ))
            .into_any_element(),
    );
    div()
        .flex()
        .flex_col()
        .gap(px(28.0))
        .child(group(
            "Watched folders",
            Some("Kitab looks in these folders when it starts and when you ask. Nothing is moved or changed. Removing a folder takes the documents found only there out of your library; ones you've opened stay."),
            rows(list),
            st,
        ))
        .into_any_element()
}

// ── Signing ──────────────────────────────────────────────────────────────

const TRUST_IDS: [&str; 12] = [
    "trust-0", "trust-1", "trust-2", "trust-3", "trust-4", "trust-5", "trust-6", "trust-7",
    "trust-8", "trust-9", "trust-10", "trust-11",
];

pub(super) fn signing(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    let mut list = Vec::new();
    match info.trusted.as_deref() {
        None => list.push(icon_row(Some("shield"), crate::i18n::tr("Loading…"), "", status("…", false, st), st)),
        Some([]) => list.push(icon_row(
            Some("shield"),
            crate::i18n::tr("No trusted certificates"),
            crate::i18n::tr("A signature from a certificate you don't trust shows as \"signer not trusted\". Add your organisation's root certificate, or the signer's own, to trust it."),
            div().into_any_element(),
            st,
        )),
        Some(certs) => {
            for (i, c) in certs.iter().enumerate() {
                let path = c.path.clone();
                let ws = ws.clone();
                let remove: Click = Box::new(move |_, cx| {
                    let path = path.clone();
                    let _ = ws.update(cx, move |ws, cx| ws.untrust_cert(path, cx));
                });
                let short: String = c.fingerprint.chars().take(23).collect();
                list.push(icon_row(
                    Some("shield"),
                    &c.subject,
                    &format!("SHA-256 {short}…"),
                    button(TRUST_IDS[i % TRUST_IDS.len()], "Remove", true, st, remove),
                    st,
                ));
            }
        }
    }
    list.push(
        div()
            .flex()
            .gap(px(8.0))
            .child(button(
                "trust-add",
                crate::i18n::tr("Add certificate…"),
                false,
                st,
                act(ws, |ws, cx| ws.add_trusted_cert(cx)),
            ))
            .into_any_element(),
    );
    div()
        .flex()
        .flex_col()
        .gap(px(28.0))
        .child(group(
            "Trusted certificates",
            Some("Kitab checks every signature on your computer: the signed bytes, the signature, and whether the signer's certificate leads to one you trust here. It never asks the internet."),
            rows(list),
            st,
        ))
        .into_any_element()
}

pub(super) fn advanced(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    let size = info
        .db_size
        .map(|b| format!(" It takes {} now.", crate::reader::human_size(b)))
        .unwrap_or_default();
    let clear_control = if info.confirm_clear {
        div()
            .flex()
            .gap(px(8.0))
            .child(button(
                "history-cancel",
                crate::i18n::tr("Cancel"),
                false,
                st,
                act(ws, |ws, cx| ws.ask_clear_history(false, cx)),
            ))
            .child(button(
                "history-confirm",
                crate::i18n::tr("Clear history"),
                true,
                st,
                act(ws, |ws, cx| ws.clear_history(cx)),
            ))
            .into_any_element()
    } else {
        button(
            "history-clear",
            crate::i18n::tr("Clear…"),
            false,
            st,
            act(ws, |ws, cx| ws.ask_clear_history(true, cx)),
        )
    };
    let reset_control = if info.confirm_reset {
        div()
            .flex()
            .gap(px(8.0))
            .child(button(
                "reset-cancel",
                crate::i18n::tr("Cancel"),
                false,
                st,
                act(ws, |ws, cx| ws.ask_restore_defaults(false, cx)),
            ))
            .child(button(
                "reset-confirm",
                crate::i18n::tr("Restore defaults"),
                true,
                st,
                act(ws, |ws, cx| ws.restore_defaults(cx)),
            ))
            .into_any_element()
    } else {
        button(
            "reset-ask",
            crate::i18n::tr("Restore…"),
            false,
            st,
            act(ws, |ws, cx| ws.ask_restore_defaults(true, cx)),
        )
    };
    let folder = kitab_os::data_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "Not available".into());
    div()
        .flex()
        .flex_col()
        .gap(px(28.0))
        .child(group(
            "Memory",
            None,
            icon_row(
                Some("memory"),
                crate::i18n::tr("Clear cached pages"),
                crate::i18n::tr("Frees the memory held by rendered pages, fonts and images. Pages render again as you read."),
                button("cache-clear", crate::i18n::tr("Clear"), false, st, act(ws, |ws, cx| ws.clear_caches(cx))),
                st,
            ),
            st,
        ))
        .child(group(
            "Welcome guide",
            None,
            icon_row(
                Some("book"),
                crate::i18n::tr("Welcome to Kitab"),
                crate::i18n::tr("The four-page guide a new Home offers. Opens it in a tab."),
                button(
                    "welcome-open",
                    crate::i18n::tr("Open"),
                    false,
                    st,
                    act(ws, |ws, cx| ws.open_welcome_later(cx)),
                ),
                st,
            ),
            st,
        ))
        .child(group(
            "Settings",
            None,
            icon_row(
                Some("refresh"),
                "Restore default settings",
                if info.confirm_reset {
                    "Put every setting back the way Kitab comes? Your library, marks, bookmarks and open tabs stay."
                } else {
                    "Theme, layout, reading and every other setting go back to how Kitab comes. Your library, marks and bookmarks stay."
                },
                reset_control,
                st,
            ),
            st,
        ))
        .child(group(
            "History",
            None,
            icon_row(
                Some("history"),
                "Clear reading history",
                if info.confirm_clear {
                    "Forget Recent files, reading positions and closed tabs? This can't be undone."
                } else {
                    "Forgets Recent files, reading positions and closed tabs. Your marks, bookmarks and open tabs stay."
                },
                clear_control,
                st,
            ),
            st,
        ))
        .child(command_line(ws, info, st))
        .child(backup_group(ws, info, st))
        .child(group(
            "Library database",
            None,
            rows(vec![
                icon_row(
                    Some("database"),
                    "Optimize the database",
                    &format!("Compacts the file that holds your library, marks and bookmarks.{size}"),
                    button("db-optimize", crate::i18n::tr("Optimize"), false, st, act(ws, |ws, cx| ws.optimize_db(cx))),
                    st,
                ),
                icon_row(
                    Some("folder-open"),
                    "Data folder",
                    &folder,
                    button("data-open", crate::i18n::tr("Show"), false, st, act(ws, |ws, cx| ws.open_data_folder(cx))),
                    st,
                ),
            ]),
            st,
        ))
        .into_any_element()
}

/// Advanced › Backup (GitHub #40): Kitab's data in one file, and back.
fn backup_group(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    let busy = info.backup_busy;
    let restore_row = match &info.restore_ready {
        Some(r) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            let days = (now - r.created_ms).max(0) / 86_400_000;
            let when = match days {
                0 => "today".to_string(),
                1 => "yesterday".to_string(),
                n => format!("{n} days ago"),
            };
            let docs = if r.documents == 1 {
                "1 document".to_string()
            } else {
                format!("{} documents", r.documents)
            };
            let home = if r.moved_home {
                " Paths in your old home folder now point to this one."
            } else {
                ""
            };
            icon_row(
                Some("history"),
                "Restore is ready",
                &format!(
                    "A backup made {when} by Kitab {}, with {docs}.{home} It replaces your settings and library when Kitab next opens; the current ones are kept in the data folder under before-restore.",
                    r.version
                ),
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(button(
                        "restore-cancel",
                        crate::i18n::tr("Cancel"),
                        false,
                        st,
                        act(ws, |ws, cx| ws.cancel_restore(cx)),
                    ))
                    .child(button(
                        "restore-quit",
                        crate::i18n::tr("Quit now"),
                        false,
                        st,
                        act(ws, |ws, cx| ws.quit_for_restore(cx)),
                    ))
                    .into_any_element(),
                st,
            )
        }
        None => icon_row(
            Some("history"),
            crate::i18n::tr("Restore from a backup"),
            crate::i18n::tr(
                "Bring back the settings and library from a backup file. It replaces what's here the next time Kitab opens.",
            ),
            button(
                "restore-pick",
                crate::i18n::tr("Restore…"),
                false,
                st,
                act(ws, |ws, cx| ws.restore_backup(cx)),
            ),
            st,
        ),
    };
    group(
        "Backup",
        Some("Keep a copy somewhere safe, for after you reinstall or move to a new computer."),
        rows(vec![
            icon_row(
                Some("download"),
                crate::i18n::tr("Back up Kitab"),
                crate::i18n::tr(
                    "Your settings, shortcuts, library, collections, reading places, bookmarks, notes and trusted certificates, in one file. Your documents themselves aren't in it.",
                ),
                button(
                    "backup-make",
                    if busy { "Working…" } else { "Back up…" },
                    false,
                    st,
                    act(ws, |ws, cx| ws.back_up(cx)),
                ),
                st,
            ),
            restore_row,
        ]),
        st,
    )
}

/// Advanced › Command line: the `kitab` command for terminals and AI agents.
fn command_line(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    use crate::i18n::tr;
    let title = tr("The kitab command");
    // Until the status has loaded (a moment after Advanced opens).
    let loading = || div().into_any_element();
    let row = if cfg!(windows) && kitab_os::packaged() {
        icon_row(
            Some("code"),
            title,
            tr("The Microsoft Store installs it. Open a new terminal and type kitab --help."),
            div().into_any_element(),
            st,
        )
    } else if cfg!(windows) {
        match info.cli {
            None => icon_row(
                Some("code"),
                tr("Add the kitab command to the terminal"),
                "",
                loading(),
                st,
            ),
            Some(c) if !c.available => icon_row(
                Some("code"),
                title,
                tr(
                    "This copy of Kitab has no bin\\kitab.exe, so there is nothing to add. The installer includes it.",
                ),
                div().into_any_element(),
                st,
            ),
            Some(c) => icon_row(
                Some("code"),
                tr("Add the kitab command to the terminal"),
                tr("Puts Kitab's bin folder on your PATH. Terminals opened after this find kitab."),
                switch("cli-path", c.on_path, st, cli_toggle(ws, !c.on_path)),
                st,
            ),
        }
    } else if cfg!(target_os = "macos") {
        match info.cli {
            None => icon_row(Some("code"), title, "", loading(), st),
            Some(c) if c.on_path => icon_row(
                Some("code"),
                title,
                tr("Installed as ~/.local/bin/kitab. That folder must be on your PATH."),
                button("cli-remove", tr("Remove"), false, st, cli_toggle(ws, false)),
                st,
            ),
            Some(_) => icon_row(
                Some("code"),
                title,
                tr("Links ~/.local/bin/kitab to Kitab. That folder must be on your PATH."),
                button(
                    "cli-install",
                    tr("Install the kitab command"),
                    false,
                    st,
                    cli_toggle(ws, true),
                ),
                st,
            ),
        }
    } else {
        icon_row(
            Some("code"),
            title,
            tr(
                "The Kitab package installs kitab in /usr/bin. With the Flatpak, type flatpak run dev.t21.kitab and then the command.",
            ),
            div().into_any_element(),
            st,
        )
    };
    group(
        "Command line",
        Some(
            "Lets you and AI agents use Kitab from a terminal: kitab markdown report.pdf, kitab merge a.pdf b.pdf -o both.pdf. Run kitab --help for everything it does.",
        ),
        row,
        st,
    )
}

/// Put the `kitab` command on PATH (`on`) or take it off, from a click.
fn cli_toggle(ws: &WeakEntity<Workspace>, on: bool) -> Click {
    let ws = ws.clone();
    Box::new(move |_, cx| {
        let _ = ws.update(cx, |ws, cx| ws.set_cli_on_path(on, cx));
    })
}

// ── About ────────────────────────────────────────────────────────────────

pub(super) fn about(ws: &WeakEntity<Workspace>, info: &SystemInfo, st: &Style) -> AnyElement {
    let version = crate::shell::VERSION;
    let (line, control) = match &info.update {
        UpdateState::Idle => (
            format!("You have version {version}."),
            button(
                "update-check",
                crate::i18n::tr("Check now"),
                false,
                st,
                act(ws, |ws, cx| ws.check_for_updates(true, cx)),
            ),
        ),
        UpdateState::Checking => ("Checking…".to_string(), status("Checking", false, st)),
        UpdateState::UpToDate => (
            format!("Kitab {version} is the latest version."),
            button(
                "update-check",
                crate::i18n::tr("Check again"),
                false,
                st,
                act(ws, |ws, cx| ws.check_for_updates(true, cx)),
            ),
        ),
        UpdateState::Available(r) if kitab_os::install::supported().is_some() => (
            format!("Kitab {} is available. You have {version}.", r.version),
            button(
                "update-install",
                crate::i18n::tr("Install"),
                false,
                st,
                act(ws, |ws, cx| ws.install_update(cx)),
            ),
        ),
        UpdateState::Available(r) if kitab_os::update::package_command().is_some() => (
            format!(
                "Kitab {} is available. You have {version}. Quit Kitab, then run {} in a terminal.",
                r.version,
                kitab_os::update::package_command().unwrap_or_default()
            ),
            button(
                "update-scoop",
                crate::i18n::tr("Copy command"),
                false,
                st,
                act(ws, |ws, cx| ws.copy_scoop_update(cx)),
            ),
        ),
        UpdateState::Available(r) => (
            format!("Kitab {} is available. You have {version}.", r.version),
            button(
                "update-view",
                crate::i18n::tr("View update"),
                false,
                st,
                // The release page in the browser: no dialog over Settings.
                act(ws, |ws, cx| ws.open_release_page(cx)),
            ),
        ),
        UpdateState::Downloading(r) => (
            format!("Downloading Kitab {}…", r.version),
            status("Downloading", false, st),
        ),
        UpdateState::Ready(r) => (
            format!(
                "Kitab {} is ready. It installs when Kitab quits, or restart now.",
                r.version
            ),
            button(
                "update-restart",
                crate::i18n::tr("Restart now"),
                false,
                st,
                act_window(ws, |ws, window, cx| ws.restart_to_update(window, cx)),
            ),
        ),
        UpdateState::Failed(e) => (
            e.clone(),
            button(
                "update-check",
                crate::i18n::tr("Try again"),
                false,
                st,
                act(ws, |ws, cx| ws.check_for_updates(true, cx)),
            ),
        ),
    };
    let link = |id: &'static str,
                glyph: &'static str,
                title: &'static str,
                body: &'static str,
                url: String| {
        // The whole row is the link; the arrow says it opens in the browser.
        crate::kbd::stop_solid(div().id(id), st)
            .rounded(px(12.0))
            .cursor_pointer()
            .hover(|d| d.opacity(0.8))
            .tip(url.clone())
            .on_click(move |_, _, cx| cx.open_url(&url))
            .child(icon_row(
                Some(glyph),
                title,
                body,
                gpui::svg()
                    .path(crate::icons::icon("external"))
                    .flex_none()
                    .size(px(16.0))
                    .text_color(st.c(|c| c.muted))
                    .into_any_element(),
                st,
            ))
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(28.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(st.c(|c| c.text))
                        .child("Kitab Reader"),
                )
                .child(
                    div()
                        .id("about-version")
                        .text_size(px(12.5))
                        .text_color(st.c(|c| c.muted))
                        .tip(crate::i18n::tr("The version you're running"))
                        .child(crate::i18n::trf("Version {version}", &[("version", version)])),
                )
                .child(
                    div()
                        .pt(px(4.0))
                        .text_size(px(12.5))
                        .text_color(st.c(|c| c.muted))
                        .child(crate::i18n::tr("Your library has a fast lane now. Rust underneath, a calm page on top. Free software by t21.")),
                ),
        )
        .when_some(kitab_os::update::managed_by(), |d, by| {
            d.child(group(
                "Updates",
                None,
                rows(vec![icon_row(
                    Some("download"),
                    &format!("Updates come through {by}"),
                    kitab_os::update::managed_hint(by),
                    div().into_any_element(),
                    st,
                )]),
                st,
            ))
        })
        .when(kitab_os::update::managed_by().is_none(), |d| d.child(group(
            "Updates",
            None,
            rows(vec![
                icon_row(Some("download"), "Check for updates", &line, control, st),
                icon_row(
                    Some("refresh"),
                    crate::i18n::tr("Check on start-up"),
                    crate::i18n::tr("Shortly after Kitab opens, and every six hours, it asks GitHub for the latest version number. Nothing about you or your files is sent."),
                    switch(
                        "update-auto",
                        st.update_check,
                        st,
                        change(ws, |s: &mut Style| s.update_check = !s.update_check),
                    ),
                    st,
                ),
            ]
            .into_iter()
            .chain(kitab_os::install::supported().map(|method| {
                icon_row(
                    Some("shield"),
                    "Install updates automatically",
                    auto_update_hint(&method),
                    switch(
                        "update-install-auto",
                        st.auto_update,
                        st,
                        change(ws, |s: &mut Style| s.auto_update = !s.auto_update),
                    ),
                    st,
                )
            }))
            .collect()),
            st,
        )))
        .child(group(
            "Links",
            None,
            rows(vec![
                link("about-guide", "book", crate::i18n::tr("Guide"), "kitab.t21.dev/docs", kitab_os::update::DOCS.to_string()),
                link("about-repo", "brand/github", crate::i18n::tr("Source code"), "github.com/pikiton/kitab", REPO.to_string()),
                link("about-changes", "history", crate::i18n::tr("What's new"), "The changelog for every version.", format!("{REPO}/blob/main/CHANGELOG.md")),
                link("about-issue", "brand/github", crate::i18n::tr("Report a problem"), "Opens a new issue on GitHub.", kitab_os::update::NEW_ISSUE.to_string()),
                link("about-privacy", "shield", crate::i18n::tr("Privacy policy"), "No telemetry; your files stay on your computer.", format!("{REPO}/blob/main/PRIVACY.md")),
                link("about-licence", "scale", crate::i18n::tr("Licence"), "GNU Affero General Public License 3.0 or later.", format!("{REPO}/blob/main/LICENSE")),
                link("about-notice", "file", crate::i18n::tr("Third-party notices"), "MuPDF, GPUI, fonts and the other parts Kitab is built from.", format!("{REPO}/blob/main/NOTICE")),
            ]),
            st,
        ))
        .into_any_element()
}

/// What Install updates automatically does here, for its row.
fn auto_update_hint(method: &kitab_os::install::Method) -> &'static str {
    use kitab_os::install::Method;
    match method {
        Method::WindowsSetup { .. } => {
            "When a check finds a new version, Kitab downloads it, checks it and installs it when you quit. Windows asks for administrator permission then."
        }
        Method::WindowsPortable { .. } => {
            "When a check finds a new version, Kitab downloads it, checks it and puts it in this folder when you quit. Your data folder stays as it is."
        }
        Method::MacBundle { .. } | Method::AppImage { .. } => {
            "When a check finds a new version, Kitab downloads it, checks it and installs it when you quit."
        }
    }
}
