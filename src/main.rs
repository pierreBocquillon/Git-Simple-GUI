// Git Simple GUI - a fast, dark Git client for Windows.
// Copyright (C) 2026 Pierre Bocquillon - https://github.com/pierreBocquillon/Git-Simple-GUI
//
// Licensed under the PolyForm Noncommercial License 1.0.0 (LICENSE file,
// https://polyformproject.org/licenses/noncommercial/1.0.0): free to use, change and share for
// any noncommercial purpose. Copies must keep the "Required Notice:" line of the LICENSE file.

//! Git Simple GUI: a clean, dark git client. Commit graph, branches, remotes and everyday git actions.
//!
//! Layout of the code:
//! - `git/`   talks to the installed `git` command and reads a repository (no UI here)
//! - `graph`  lays the commits out in lanes for the graph (pure logic)
//! - `avatars` authors' GitHub profile pictures, downloaded in the background
//! - `github` the optional GitHub account (token kept in the Windows Credential Manager)
//! - `update` newer releases on GitHub: check, download and run the installer
//! - `i18n`   every text shown on screen, in English, French, German and Spanish
//! - `app/`   application state: open tabs, background jobs, actions, undo/redo, settings
//! - `ui/`    everything drawn on screen (panels, graph, dialogs, menus, theme)
//!
//! Each frame, the UI draws itself from the state and pushes `Action`s; the app applies them after.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;

mod app;
mod avatars;
mod git;
mod github;
mod graph;
mod ui;
mod update;

use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
/// A 160 px copy of the logo: quick to decode, for the window icon and the splash screen.
const LOGO_SMALL_PNG: &[u8] = include_bytes!("../assets/logo_small.png");

fn main() -> eframe::Result<()> {
    // Folders given on the command line are opened as tabs.
    let open: Vec<PathBuf> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .collect();

    let small = image::load_from_memory(LOGO_SMALL_PNG)
        .expect("logo")
        .to_rgba8();
    let (w, h) = small.dimensions();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Git Simple GUI")
        .with_app_id("git-simple-gui")
        .with_inner_size([1480.0, 900.0])
        .with_min_inner_size([980.0, 600.0])
        // No Windows title bar: the top bar draws its own (see ui::window_frame).
        .with_decorations(false)
        .with_icon(egui::IconData {
            rgba: small.clone().into_raw(),
            width: w,
            height: h,
        });
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Git Simple GUI",
        options,
        Box::new(move |cc| {
            ui::theme::install_fonts(&cc.egui_ctx);
            ui::theme::apply_style(&cc.egui_ctx);
            if let Some(lang) = app::startup_language() {
                i18n::set(lang);
            }
            let splash =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
            let splash = cc
                .egui_ctx
                .load_texture("splash", splash, egui::TextureOptions::LINEAR);
            Ok(Box::new(Boot {
                open: Some(open),
                splash,
                frames: 0,
                app: None,
            }))
        }),
    )
}

/// Shows a splash screen right away, then builds the app (reading the saved state and the
/// current repository can take a moment), so nobody thinks the app did not start.
struct Boot {
    open: Option<Vec<PathBuf>>,
    splash: egui::TextureHandle,
    frames: u32,
    app: Option<app::GitApp>,
}

impl eframe::App for Boot {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(app) = &mut self.app {
            app.update(ctx, frame);
            return;
        }
        ui::splash::show(ctx, &self.splash);
        self.frames += 1;
        // The first frame is on screen before the (blocking) loading starts.
        if self.frames >= 2 {
            let logo = image::load_from_memory(LOGO_PNG).expect("logo").to_rgba8();
            let logo =
                image::imageops::resize(&logo, 320, 320, image::imageops::FilterType::Triangle);
            let logo = egui::ColorImage::from_rgba_unmultiplied([320, 320], logo.as_raw());
            let open = self.open.take().unwrap_or_default();
            self.app = Some(app::GitApp::new(ctx, open, logo));
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(app) = &mut self.app {
            app.on_exit(gl);
        }
    }
}
