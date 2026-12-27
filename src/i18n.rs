use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
pub enum AppLanguage {
    #[default]
    Auto,
    Japanese,
    English,
    ChineseSimplified,
}

impl<'de> Deserialize<'de> for AppLanguage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val {
            serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "japanese" | "ja" => Self::Japanese,
                "english" | "en" => Self::English,
                "chinesesimplified" | "zh-hans" | "zh_hans" | "zh-cn" | "zh_cn" | "zh" => {
                    Self::ChineseSimplified
                }
                _ => Self::Auto,
            },
            _ => Self::Auto,
        })
    }
}

impl AppLanguage {
    pub const ALL_OPTIONS: [Self; 4] = [
        Self::Auto,
        Self::Japanese,
        Self::English,
        Self::ChineseSimplified,
    ];

    #[cfg(test)]
    pub const SUPPORTED: [Self; 3] = [Self::Japanese, Self::English, Self::ChineseSimplified];

    pub fn resolve(self) -> Self {
        if self != Self::Auto {
            return self;
        }
        resolve_locale_name(&crate::win32::system_locale_name())
    }

    /// Quick toggle between Japanese and English (or Japanese if currently Chinese).
    pub fn quick_toggle(self) -> Self {
        match self.resolve() {
            Self::Japanese => Self::English,
            Self::English | Self::ChineseSimplified | Self::Auto => Self::Japanese,
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self.resolve() {
            Self::Japanese => "JA",
            Self::English => "EN",
            Self::ChineseSimplified => "中文",
            Self::Auto => "EN",
        }
    }

    pub fn native_label(self, loc: &Localizer) -> String {
        match self {
            Self::Auto => loc.get("language.auto").to_string(),
            Self::Japanese => "日本語".to_string(),
            Self::English => "English".to_string(),
            Self::ChineseSimplified => "简体中文".to_string(),
        }
    }

    pub fn font_family(self) -> &'static str {
        match self.resolve() {
            Self::Japanese => "Yu Gothic UI",
            Self::ChineseSimplified => "Microsoft YaHei UI",
            _ => "Segoe UI",
        }
    }
}

pub fn resolve_locale_name(locale: &str) -> AppLanguage {
    let lower = locale.trim().to_ascii_lowercase();
    if lower.starts_with("ja") {
        return AppLanguage::Japanese;
    }
    if lower.starts_with("zh") {
        return AppLanguage::ChineseSimplified;
    }
    AppLanguage::English
}

const JA_JSON: &str = include_str!("../locales/ja.json");
const EN_JSON: &str = include_str!("../locales/en.json");
const ZH_HANS_JSON: &str = include_str!("../locales/zh-Hans.json");

struct ResourceMaps {
    ja: HashMap<String, String>,
    en: HashMap<String, String>,
    zh_hans: HashMap<String, String>,
}

fn maps() -> &'static ResourceMaps {
    static MAPS: OnceLock<ResourceMaps> = OnceLock::new();
    MAPS.get_or_init(|| ResourceMaps {
        ja: serde_json::from_str(JA_JSON).expect("locales/ja.json must be valid JSON"),
        en: serde_json::from_str(EN_JSON).expect("locales/en.json must be valid JSON"),
        zh_hans: serde_json::from_str(ZH_HANS_JSON)
            .expect("locales/zh-Hans.json must be valid JSON"),
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Localizer {
    resolved: AppLanguage,
}

impl Localizer {
    pub fn new(lang: AppLanguage) -> Self {
        Self {
            resolved: lang.resolve(),
        }
    }

    pub fn is_japanese(self) -> bool {
        self.resolved == AppLanguage::Japanese
    }

    pub fn get(&self, key: &str) -> &str {
        let all = maps();
        let primary = match self.resolved {
            AppLanguage::Japanese => &all.ja,
            AppLanguage::ChineseSimplified => &all.zh_hans,
            AppLanguage::English | AppLanguage::Auto => &all.en,
        };
        primary
            .get(key)
            .or_else(|| all.en.get(key))
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn fmt(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut s = self.get(key).to_string();
        for (name, value) in args {
            s = s.replace(&format!("{{{name}}}"), value);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_locale_files_have_identical_non_empty_keys() {
        let all = maps();
        let en_keys: BTreeSet<&String> = all.en.keys().collect();
        let ja_keys: BTreeSet<&String> = all.ja.keys().collect();
        let zh_keys: BTreeSet<&String> = all.zh_hans.keys().collect();

        assert!(!en_keys.is_empty());
        assert_eq!(en_keys, ja_keys, "ja.json keys must match en.json");
        assert_eq!(en_keys, zh_keys, "zh-Hans.json keys must match en.json");

        for lang in AppLanguage::SUPPORTED {
            let loc = Localizer::new(lang);
            for k in &en_keys {
                assert!(
                    !loc.get(k).trim().is_empty(),
                    "Empty value for key '{k}' in {lang:?}"
                );
            }
        }
    }

    #[test]
    fn locale_resolution_and_quick_toggle_work() {
        assert_eq!(resolve_locale_name("ja-JP"), AppLanguage::Japanese);
        assert_eq!(resolve_locale_name("en-US"), AppLanguage::English);
        assert_eq!(resolve_locale_name("zh-CN"), AppLanguage::ChineseSimplified);
        assert_eq!(resolve_locale_name("fr-FR"), AppLanguage::English);
        assert_eq!(AppLanguage::Japanese.quick_toggle(), AppLanguage::English);
        assert_eq!(AppLanguage::English.quick_toggle(), AppLanguage::Japanese);
    }
}
