use std::{
    fs::{read_to_string, write},
    path::PathBuf,
};

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use tracing::info;

use crate::state::{AppSettings, Channel, RadioAppState};

pub fn settings_path() -> Option<PathBuf> {
    // Inside Flatpak, home::home_dir() returns the sandboxed home
    // (~/.var/app/<id>/). Use the real $HOME so the settings file
    // stays at ~/Valinor.toml on the host (requires --filesystem=host).
    if std::env::var("FLATPAK_ID").is_ok() {
        let home = std::env::var("HOME").ok()?;
        return Some(PathBuf::from(home).join("Valinor.toml"));
    }

    let home_dir = home::home_dir()?;

    let settings_path = home_dir.join("Valinor.toml");

    Some(settings_path)
}

pub fn load_settings() -> Option<AppSettings> {
    let settings_path = settings_path()?;

    // Make sure the parent directory exists, otherwise the write below (and
    // the settings watcher) would fail permanently.
    if let Some(parent) = settings_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // Create if it doesn't exist
    if std::fs::metadata(&settings_path).is_err() {
        let default_settings_content = match toml::to_string(&AppSettings::default()) {
            Ok(content) => content,
            Err(err) => {
                info!("Failed to serialize the default settings: {err}");
                return None;
            }
        };
        if let Err(err) = write(&settings_path, default_settings_content) {
            info!("Failed to create the settings file {settings_path:?}: {err}");
            return None;
        }
        info!("Settings file didn't exist, so one was created.");
    }

    let settings_content = match read_to_string(&settings_path) {
        Ok(content) => content,
        Err(err) => {
            info!("Failed to read the settings file {settings_path:?}: {err}");
            return None;
        }
    };

    let settings: AppSettings = match toml::from_str(&settings_content) {
        Ok(settings) => settings,
        Err(err) => {
            info!("Failed to parse the settings file {settings_path:?}: {err}");
            return None;
        }
    };

    Some(settings)
}

/// Persist the settings to the settings file, logging instead of panicking
/// on failure.
pub fn save_settings(settings: &AppSettings) {
    let Some(settings_path) = settings_path() else {
        info!("Failed to resolve the settings file path, so the settings weren't saved.");
        return;
    };

    match toml::to_string(settings) {
        Ok(content) => {
            if let Err(err) = write(&settings_path, content) {
                info!("Failed to write the settings file: {err}");
            }
        }
        Err(err) => info!("Failed to serialize the settings: {err}"),
    }
}

pub async fn watch_settings(mut radio_app_state: RadioAppState) -> Option<()> {
    let (tx, mut rx) = futures_channel::mpsc::unbounded::<()>();

    let settings_path = settings_path()?;

    // Watch the parent directory instead of the file itself: editors commonly
    // save atomically (write a temp file, then rename it over the target),
    // which replaces the inode and silently breaks a watch on the file.
    let watch_dir = settings_path.parent()?.to_path_buf();
    let watched_path = settings_path.clone();

    let mut watcher = RecommendedWatcher::new(
        move |ev: notify::Result<Event>| {
            let Ok(ev) = ev else {
                return;
            };
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                return;
            }
            if ev.paths.iter().any(|path| path == &watched_path) {
                let _ = tx.unbounded_send(());
            }
        },
        Config::default(),
    )
    .ok()?;

    watcher
        .watch(&watch_dir, RecursiveMode::NonRecursive)
        .ok()?;

    while rx.recv().await.is_ok() {
        // Coalesce the burst of events a single save produces.
        while rx.try_recv().is_ok() {}

        let settings = load_settings();
        if let Some(settings) = settings {
            let mut app_state = radio_app_state.write_channel(Channel::Settings);
            app_state.set_settings(settings);
        } else {
            info!("Failed to update in-memory settings with the newest changes.")
        }
    }

    Some(())
}
