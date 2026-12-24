use super::Track;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct WaveTaste {
    pub artist_scores: HashMap<String, f32>,
    pub cooldown_keys: HashSet<String>,
    pub disliked_keys: HashSet<String>,
    pub disliked_artist_counts: HashMap<String, usize>,
    pub seeds: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveOption {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveCategory {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub multi: bool,
    pub options: Vec<WaveOption>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveSettings {
    #[serde(default)]
    pub mix_id: Option<String>,
    #[serde(default)]
    pub categories: Vec<WaveCategory>,
}

pub fn unified_wave_settings() -> WaveSettings {
    wave_settings_template(
        None,
        &[
            ("energetic", "Бодро"),
            ("happy", "Весело"),
            ("calm", "Спокойно"),
            ("sad", "Грустно"),
            ("focus", "Фокус"),
        ],
    )
}

pub(crate) fn demo_wave_settings() -> WaveSettings {
    wave_settings_template(
        Some("vk_mix".into()),
        &[
            ("energetic", "Бодро"),
            ("happy", "Весело"),
            ("calm", "Спокойно"),
            ("sad", "Грустно"),
        ],
    )
}

fn wave_settings_template(mix_id: Option<String>, moods: &[(&str, &str)]) -> WaveSettings {
    let option = |id: &str, title: &str| WaveOption {
        id: id.into(),
        title: title.into(),
        selected: false,
    };
    WaveSettings {
        mix_id,
        categories: vec![
            WaveCategory {
                id: "mood".into(),
                title: "Настроение".into(),
                multi: false,
                options: moods.iter().map(|(id, title)| option(id, title)).collect(),
            },
            WaveCategory {
                id: "diversity".into(),
                title: "Узнаваемость".into(),
                multi: false,
                options: vec![
                    option("favorite", "Любимое"),
                    option("familiar", "Знакомое"),
                    option("discovery", "Новое"),
                ],
            },
            WaveCategory {
                id: "language".into(),
                title: "Язык".into(),
                multi: false,
                options: vec![
                    option("ru", "Русский"),
                    option("foreign", "Иностранный"),
                    option("instrumental", "Без слов"),
                ],
            },
        ],
    }
}
