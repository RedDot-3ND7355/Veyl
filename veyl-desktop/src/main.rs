// No console window beside the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod browser;
mod clipboard;
mod demo;
mod entry_panel;
mod hello;
mod icons;
mod import;
mod lock;
mod modals;
mod pwned;
mod qr;
mod restore;
mod settings;
mod setup;
mod startup;
mod theme;
mod trash;
mod tray;
#[cfg(test)]
mod ui_tests;
mod vault_view;
mod widgets;

use std::{path::PathBuf, sync::Arc};

use eframe::egui::{IconData, ViewportBuilder};

#[global_allocator]
static HEAP: veyl_guard::WipingHeap = veyl_guard::WipingHeap;

const USAGE: &str = "Usage: veyl [--demo] [--data-dir FOLDER] [--background]";

fn main() {
    veyl_guard::harden();
    let mut demo = false;
    let mut background = false;
    let mut root = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--demo") => demo = true,
            Some(startup::FLAG) => background = true,
            Some("--data-dir") => match args.next() {
                Some(path) => root = Some(PathBuf::from(path)),
                None => return fail(USAGE),
            },
            _ => return fail(USAGE),
        }
    }
    let Some(root) = root.or_else(|| dirs::data_local_dir().map(|d| d.join("Veyl"))) else {
        return fail("Veyl could not find your app data folder. Start it with --data-dir FOLDER.");
    };

    let Some(_held) = app::only_one(&root, background) else { return };

    let _ = startup::refresh();

    let icon = IconData {
        rgba: include_bytes!("../assets/icon-128.rgba").to_vec(),
        width: 128,
        height: 128,
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Veyl")
            .with_app_id("veyl")
            .with_icon(Arc::new(icon))
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_active(!background),
        centered: true,
        ..Default::default()
    };
    let started = eframe::run_native(
        "Veyl",
        options,
        Box::new(move |cc| {
            let app = app::Veyl::new(&cc.egui_ctx, root, demo)?;
            if background {
                // Into the tray, if there is one to come back from.
                if app.settings.close_to_tray && app.tray.is_some() {
                    startup::hide(cc);
                } else {
                    startup::minimize(cc);
                }
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = started {
        fail(&format!("Veyl could not start.\n\n{e}\n\nUpdating your graphics driver may help."));
    }
}

fn fail(message: &str) {
    eprintln!("{message}");
    #[cfg(windows)]
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Veyl")
        .set_description(message)
        .show();
}
