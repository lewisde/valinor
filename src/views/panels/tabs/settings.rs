#[allow(non_snake_case)]
pub mod Settings {
    use std::path::Path;

    use crate::{
        fs::FSReadTransportInterface,
        settings::settings_path,
        state::{AppState, RadioAppState},
        views::panels::tabs::editor::EditorTab,
    };

    pub fn open_with(radio_app_state: RadioAppState, app_state: &mut AppState) {
        // If the home directory can't be resolved there is no settings file
        // to open; log instead of panicking.
        let Some(settings_path) = settings_path() else {
            tracing::info!(
                "Failed to resolve the settings file path, so the Settings tab wasn't opened."
            );
            return;
        };

        let content = match toml::to_string(&app_state.settings) {
            Ok(content) => content,
            Err(err) => {
                tracing::info!("Failed to serialize the settings: {err}");
                return;
            }
        };

        EditorTab::open_with(
            radio_app_state,
            app_state,
            settings_path,
            Box::new(MemoryTransport(content)),
        );
    }

    struct MemoryTransport(String);

    #[async_trait::async_trait]
    impl FSReadTransportInterface for MemoryTransport {
        async fn read_to_string(&self, _path: &Path) -> smol::io::Result<String> {
            Ok(self.0.clone())
        }
    }
}
