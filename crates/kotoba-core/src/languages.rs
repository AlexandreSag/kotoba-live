//! Language metadata: display names in the three UI languages and canonicalization helpers.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageEntry {
    pub code: String,
    /// English name.
    pub en: String,
    /// French name.
    pub fr: String,
    /// Japanese name.
    pub ja: String,
    /// Endonym (name in the language itself).
    pub native: String,
    pub rtl: bool,
}

macro_rules! lang {
    ($code:expr, $en:expr, $fr:expr, $ja:expr, $native:expr) => {
        LanguageEntry {
            code: $code.into(),
            en: $en.into(),
            fr: $fr.into(),
            ja: $ja.into(),
            native: $native.into(),
            rtl: false,
        }
    };
}

/// Every language code the user can pick for recognition or translation.
pub fn language_catalog() -> Vec<LanguageEntry> {
    vec![
        lang!(
            "af",
            "Afrikaans",
            "Afrikaans",
            "アフリカーンス語",
            "Afrikaans"
        ),
        lang!("am", "Amharic", "Amharique", "アムハラ語", "አማርኛ"),
        lang!("ar", "Arabic", "Arabe", "アラビア語", "العربية"),
        lang!(
            "ar-EG",
            "Arabic (Egyptian)",
            "Arabe (égyptien)",
            "アラビア語（エジプト）",
            "العربية المصرية"
        ),
        lang!(
            "ar-Gulf",
            "Arabic (Gulf)",
            "Arabe (golfe)",
            "アラビア語（湾岸）",
            "العربية الخليجية"
        ),
        lang!(
            "ar-Levantine",
            "Arabic (Levantine)",
            "Arabe (levantin)",
            "アラビア語（レバント）",
            "العربية الشامية"
        ),
        lang!("as", "Assamese", "Assamais", "アッサム語", "অসমীয়া"),
        lang!(
            "az",
            "Azerbaijani",
            "Azéri",
            "アゼルバイジャン語",
            "Azərbaycan dili"
        ),
        lang!("ba", "Bashkir", "Bachkir", "バシキール語", "Башҡорт теле"),
        lang!(
            "be",
            "Belarusian",
            "Biélorusse",
            "ベラルーシ語",
            "Беларуская"
        ),
        lang!("bg", "Bulgarian", "Bulgare", "ブルガリア語", "Български"),
        lang!("bn", "Bengali", "Bengali", "ベンガル語", "বাংলা"),
        lang!("bs", "Bosnian", "Bosnien", "ボスニア語", "Bosanski"),
        lang!("cs", "Czech", "Tchèque", "チェコ語", "Čeština"),
        lang!("da", "Danish", "Danois", "デンマーク語", "Dansk"),
        lang!("de", "German", "Allemand", "ドイツ語", "Deutsch"),
        lang!("el", "Greek", "Grec", "ギリシャ語", "Ελληνικά"),
        lang!("en", "English", "Anglais", "英語", "English"),
        lang!("es", "Spanish", "Espagnol", "スペイン語", "Español"),
        lang!("et", "Estonian", "Estonien", "エストニア語", "Eesti"),
        lang!("fa", "Persian", "Persan", "ペルシア語", "فارسی"),
        lang!("fi", "Finnish", "Finnois", "フィンランド語", "Suomi"),
        lang!("fr", "French", "Français", "フランス語", "Français"),
        lang!("gu", "Gujarati", "Gujarati", "グジャラート語", "ગુજરાતી"),
        lang!("he", "Hebrew", "Hébreu", "ヘブライ語", "עברית"),
        lang!("hi", "Hindi", "Hindi", "ヒンディー語", "हिन्दी"),
        lang!("hr", "Croatian", "Croate", "クロアチア語", "Hrvatski"),
        lang!("hu", "Hungarian", "Hongrois", "ハンガリー語", "Magyar"),
        lang!("hy", "Armenian", "Arménien", "アルメニア語", "Հայերեն"),
        lang!(
            "id",
            "Indonesian",
            "Indonésien",
            "インドネシア語",
            "Bahasa Indonesia"
        ),
        lang!("is", "Icelandic", "Islandais", "アイスランド語", "Íslenska"),
        lang!("it", "Italian", "Italien", "イタリア語", "Italiano"),
        lang!("ja", "Japanese", "Japonais", "日本語", "日本語"),
        lang!(
            "ja-Hira",
            "Japanese (Hiragana)",
            "Japonais (hiragana)",
            "日本語（ひらがな）",
            "日本語（ひらがな）"
        ),
        lang!(
            "ja-Kana",
            "Japanese (Katakana)",
            "Japonais (katakana)",
            "日本語（カタカナ）",
            "日本語（カタカナ）"
        ),
        lang!("ka", "Georgian", "Géorgien", "ジョージア語", "ქართული"),
        lang!("kk", "Kazakh", "Kazakh", "カザフ語", "Қазақ тілі"),
        lang!("km", "Khmer", "Khmer", "クメール語", "ខ្មែរ"),
        lang!("kn", "Kannada", "Kannada", "カンナダ語", "ಕನ್ನಡ"),
        lang!("ko", "Korean", "Coréen", "韓国語", "한국어"),
        lang!(
            "ku-Kurmanji",
            "Kurdish (Kurmanji)",
            "Kurde (kurmandji)",
            "クルド語（クルマンジー）",
            "Kurmancî"
        ),
        lang!(
            "ku-Sorani",
            "Kurdish (Sorani)",
            "Kurde (sorani)",
            "クルド語（ソラニー）",
            "سۆرانی"
        ),
        lang!("ky", "Kyrgyz", "Kirghiz", "キルギス語", "Кыргызча"),
        lang!("lo", "Lao", "Lao", "ラオ語", "ລາວ"),
        lang!("lt", "Lithuanian", "Lituanien", "リトアニア語", "Lietuvių"),
        lang!("lv", "Latvian", "Letton", "ラトビア語", "Latviešu"),
        lang!(
            "mk",
            "Macedonian",
            "Macédonien",
            "マケドニア語",
            "Македонски"
        ),
        lang!("ml", "Malayalam", "Malayalam", "マラヤーラム語", "മലയാളം"),
        lang!("mn", "Mongolian", "Mongol", "モンゴル語", "Монгол"),
        lang!("mr", "Marathi", "Marathi", "マラーティー語", "मराठी"),
        lang!("ms", "Malay", "Malais", "マレー語", "Bahasa Melayu"),
        lang!("my", "Burmese", "Birman", "ビルマ語", "မြန်မာ"),
        lang!("nl", "Dutch", "Néerlandais", "オランダ語", "Nederlands"),
        lang!("no", "Norwegian", "Norvégien", "ノルウェー語", "Norsk"),
        lang!(
            "no-Bokmål",
            "Norwegian (Bokmål)",
            "Norvégien (bokmål)",
            "ノルウェー語（ブークモール）",
            "Norsk bokmål"
        ),
        lang!(
            "no-Nynorsk",
            "Norwegian (Nynorsk)",
            "Norvégien (nynorsk)",
            "ノルウェー語（ニーノシュク）",
            "Norsk nynorsk"
        ),
        lang!("or", "Odia", "Odia", "オリヤー語", "ଓଡ଼ିଆ"),
        lang!("pa", "Punjabi", "Pendjabi", "パンジャブ語", "ਪੰਜਾਬੀ"),
        lang!("pl", "Polish", "Polonais", "ポーランド語", "Polski"),
        lang!("pt", "Portuguese", "Portugais", "ポルトガル語", "Português"),
        lang!("ro", "Romanian", "Roumain", "ルーマニア語", "Română"),
        lang!("ru", "Russian", "Russe", "ロシア語", "Русский"),
        lang!("si", "Sinhala", "Cinghalais", "シンハラ語", "සිංහල"),
        lang!("sk", "Slovak", "Slovaque", "スロバキア語", "Slovenčina"),
        lang!("sl", "Slovenian", "Slovène", "スロベニア語", "Slovenščina"),
        lang!("sq", "Albanian", "Albanais", "アルバニア語", "Shqip"),
        lang!("sr", "Serbian", "Serbe", "セルビア語", "Српски"),
        lang!(
            "sr_latn",
            "Serbian (Latin)",
            "Serbe (latin)",
            "セルビア語（ラテン文字）",
            "Srpski (latinica)"
        ),
        lang!("sv", "Swedish", "Suédois", "スウェーデン語", "Svenska"),
        lang!("ta", "Tamil", "Tamoul", "タミル語", "தமிழ்"),
        lang!("te", "Telugu", "Télougou", "テルグ語", "తెలుగు"),
        lang!("tg", "Tajik", "Tadjik", "タジク語", "Тоҷикӣ"),
        lang!("th", "Thai", "Thaï", "タイ語", "ไทย"),
        lang!("tk", "Turkmen", "Turkmène", "トルクメン語", "Türkmençe"),
        lang!("tr", "Turkish", "Turc", "トルコ語", "Türkçe"),
        lang!("tt", "Tatar", "Tatar", "タタール語", "Татарча"),
        lang!("uk", "Ukrainian", "Ukrainien", "ウクライナ語", "Українська"),
        lang!("ur", "Urdu", "Ourdou", "ウルドゥー語", "اردو"),
        lang!(
            "uz-Latn",
            "Uzbek (Latin)",
            "Ouzbek (latin)",
            "ウズベク語（ラテン文字）",
            "O‘zbekcha"
        ),
        lang!(
            "uz-Cyrl",
            "Uzbek (Cyrillic)",
            "Ouzbek (cyrillique)",
            "ウズベク語（キリル文字）",
            "Ўзбекча"
        ),
        lang!("vi", "Vietnamese", "Vietnamien", "ベトナム語", "Tiếng Việt"),
        lang!("yue", "Cantonese", "Cantonais", "広東語", "粵語"),
        lang!("zh", "Chinese", "Chinois", "中国語", "中文"),
        lang!(
            "zh-Hans",
            "Chinese (Simplified)",
            "Chinois (simplifié)",
            "中国語（簡体字）",
            "简体中文"
        ),
        lang!(
            "zh-Hant",
            "Chinese (Traditional)",
            "Chinois (traditionnel)",
            "中国語（繁体字）",
            "繁體中文"
        ),
    ]
}

/// Look up a catalog entry by code (case-insensitive, `_`/`-` tolerant).
pub fn language_entry(code: &str) -> Option<LanguageEntry> {
    let catalog = language_catalog();
    let key = canon_key(code);
    catalog
        .iter()
        .find(|e| canon_key(&e.code) == key)
        .cloned()
        .or_else(|| {
            // Variant fallback: "ar-EG" → "ar", "ja-Kana" → "ja"
            let base = base_language(code);
            catalog
                .iter()
                .find(|e| canon_key(&e.code) == canon_key(&base))
                .cloned()
        })
}

fn canon_key(code: &str) -> String {
    code.trim().replace('_', "-").to_ascii_lowercase()
}

/// Base ISO code: `ja-Hira` → `ja`, `zh-Hans` → `zh`, `sr_latn` → `sr`.
pub fn base_language(code: &str) -> String {
    let normalized = code.trim().replace('_', "-");
    normalized
        .split(['-', '_'])
        .next()
        .unwrap_or(normalized.as_str())
        .to_ascii_lowercase()
}

/// Human-readable language name in the given UI locale ("fr", "en", "ja").
pub fn display_language(code: &str, locale: &str) -> String {
    match language_entry(code) {
        Some(e) => match locale {
            "fr" => e.fr,
            "ja" => e.ja,
            _ => e.en,
        },
        None => code.to_string(),
    }
}

/// True when two codes designate the same base language (e.g. `ja-Hira` and `ja`).
pub fn same_language(a: &str, b: &str) -> bool {
    canon_key(a) == canon_key(b) || base_language(a) == base_language(b)
}

/// Normalize a translation language code to the codes used by translation packs.
pub fn translation_code(code: &str) -> String {
    match code {
        "ja-Hira" | "ja-Kana" => "ja".into(),
        "zh-Hans" | "zh-Hant" => "zh".into(),
        "sr_latn" => "sr".into(),
        other if other.starts_with("ar-") => "ar".into(),
        other if other.starts_with("no-") => "no".into(),
        other if other.starts_with("uz-") => "uz".into(),
        other => other.to_ascii_lowercase(),
    }
}

/// Normalize a language code as it should be passed to TinyASR.
pub fn asr_code(code: &str) -> String {
    match code.to_ascii_lowercase().replace('_', "-").as_str() {
        "sr-latn" => "sr_latn".into(),
        "no-bokmal" | "no-bokmål" => "no-Bokmål".into(),
        "no-nynorsk" => "no-Nynorsk".into(),
        "ja-hira" | "ja-hiragana" => "ja-Hira".into(),
        "ja-kana" | "ja-katakana" => "ja-Kana".into(),
        "zh-hans" | "zh-cn" => "zh-Hans".into(),
        "zh-hant" | "zh-tw" => "zh-Hant".into(),
        other => match other {
            "uz-latn" => "uz-Latn".into(),
            "uz-cyrl" => "uz-Cyrl".into(),
            "ku-kurmanji" => "ku-Kurmanji".into(),
            "ku-sorani" => "ku-Sorani".into(),
            "ar-eg" => "ar-EG".into(),
            "ar-gulf" => "ar-Gulf".into(),
            "ar-levantine" => "ar-Levantine".into(),
            _ => other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_codes() {
        assert_eq!(base_language("ja-Hira"), "ja");
        assert_eq!(base_language("sr_latn"), "sr");
        assert_eq!(translation_code("zh-Hant"), "zh");
        assert_eq!(translation_code("ja-Kana"), "ja");
        assert_eq!(translation_code("fr"), "fr");
        assert_eq!(asr_code("JA-hira"), "ja-Hira");
        assert_eq!(asr_code("sr-latn"), "sr_latn");
        assert!(same_language("ja-Kana", "ja"));
        assert!(!same_language("fr", "de"));
    }

    #[test]
    fn names_are_localized() {
        assert_eq!(display_language("fr", "fr"), "Français");
        assert_eq!(display_language("fr", "en"), "French");
        assert_eq!(display_language("fr", "ja"), "フランス語");
        assert_eq!(display_language("xx-unknown", "fr"), "xx-unknown");
        assert_eq!(display_language("ja-Hira", "en"), "Japanese (Hiragana)");
        assert_eq!(language_entry("ar-EG").unwrap().en, "Arabic (Egyptian)");
    }
}
