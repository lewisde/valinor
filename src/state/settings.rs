use serde::{Deserialize, Serialize, Serializer};
use tracing::info;

use crate::settings::load_settings;

fn human_number_serializer<S>(value: &f32, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_f64((*value as f64 * 100.0).trunc() / 100.0)
}
#[derive(Serialize, Deserialize, Debug)]
pub struct EditorSettings {
    #[serde(serialize_with = "human_number_serializer")]
    pub(crate) font_size: f32,
    #[serde(serialize_with = "human_number_serializer")]
    pub(crate) line_height: f32,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            line_height: 1.6_f32,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct AppSettings {
    pub(crate) editor: EditorSettings,
    /// Local AI endpoint and model choices. Off by default.
    #[serde(default)]
    pub(crate) ai: crate::llm::AiSettings,
}

impl AppSettings {
    pub fn load() -> Self {
        load_settings().unwrap_or_else(|| {
            info!("Failed to load settings, using defaults.");
            Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_numbers_are_truncated_to_two_decimals() {
        let settings = AppSettings {
            editor: EditorSettings {
                font_size: 14.004,
                line_height: 1.678,
            },
            ai: Default::default(),
        };

        let content = toml::to_string(&settings).unwrap();
        assert!(content.contains("font_size = 14.0"), "{content}");
        assert!(content.contains("line_height = 1.67"), "{content}");
    }

    #[test]
    fn settings_round_trip_through_toml() {
        let settings = AppSettings {
            editor: EditorSettings {
                font_size: 16.5,
                line_height: 1.5,
            },
            ai: Default::default(),
        };

        let content = toml::to_string(&settings).unwrap();
        let parsed: AppSettings = toml::from_str(&content).unwrap();
        assert_eq!(parsed.editor.font_size, 16.5);
        assert_eq!(parsed.editor.line_height, 1.5);
    }

    #[test]
    fn settings_files_without_an_ai_section_still_load() {
        let content = "[editor]\nfont_size = 14.0\nline_height = 1.6\n";
        let parsed: AppSettings = toml::from_str(content).unwrap();
        assert_eq!(parsed.ai, Default::default());
        assert!(!parsed.ai.enabled);
    }

    #[test]
    fn default_settings_use_the_documented_values() {
        let settings = AppSettings::default();
        assert_eq!(settings.editor.font_size, 14.0);
        assert_eq!(settings.editor.line_height, 1.6);
    }
}
