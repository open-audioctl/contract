//! POSIX / BCP-47 locale parsing and translation catalog resolution.

use std::collections::BTreeMap;
use std::fmt;

/// Default fallback language required from every driver.
pub const BASELINE_LOCALE: &str = "en";

/// Normalized Linux/BCP-47 locale tag (e.g. `ru-RU`, `en-US`, `ja`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Locale {
    language: String,
    region: Option<String>,
}

impl Locale {
    /// Parse a POSIX (`ru_RU.UTF-8`, `sr_RS@latin`) or BCP-47 (`ru-RU`, `en`) locale string.
    ///
    /// Invalid, empty, `"C"`, or `"POSIX"` inputs normalize to `"en"`.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        let stripped = trimmed
            .split('.')
            .next()
            .unwrap_or("")
            .split('@')
            .next()
            .unwrap_or("");
        if stripped.is_empty()
            || stripped.eq_ignore_ascii_case("c")
            || stripped.eq_ignore_ascii_case("posix")
        {
            return Self::english();
        }
        let mut parts = stripped.split(['_', '-']).filter(|p| !p.is_empty());
        let Some(lang) = parts.next() else {
            return Self::english();
        };
        if !lang.bytes().all(|b| b.is_ascii_alphabetic()) || !(2..=3).contains(&lang.len()) {
            return Self::english();
        }
        let language = lang.to_ascii_lowercase();
        let region = parts
            .next()
            .filter(|r| r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(str::to_ascii_uppercase);
        Self { language, region }
    }

    /// Parse `raw`, falling back to `session_fallback` when `raw` is empty or whitespace.
    #[must_use]
    pub fn parse_or_session(raw: &str, session_fallback: &str) -> Self {
        if raw.trim().is_empty() {
            Self::parse(session_fallback)
        } else {
            Self::parse(raw)
        }
    }

    /// Baseline English locale (`"en"`).
    #[must_use]
    pub fn english() -> Self {
        Self {
            language: BASELINE_LOCALE.to_owned(),
            region: None,
        }
    }

    /// Base ISO-639 language code (`"ru"`, `"en"`, `"ja"`).
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Optional ISO-3166 region code (`"RU"`, `"US"`).
    #[must_use]
    pub fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }

    /// Canonical tag (`"ru-RU"` or `"ru"`).
    #[must_use]
    pub fn canonical_tag(&self) -> String {
        match &self.region {
            Some(reg) => format!("{}-{reg}", self.language),
            None => self.language.clone(),
        }
    }

    /// Ordered lookup fallback chain: `[lang-REGION, lang, "en"]` without duplicates.
    #[must_use]
    pub fn fallback_chain(&self) -> Vec<String> {
        let mut chain = Vec::with_capacity(3);
        if self.region.is_some() {
            chain.push(self.canonical_tag());
        }
        if !chain.iter().any(|item| item == &self.language) {
            chain.push(self.language.clone());
        }
        if !chain.iter().any(|item| item == BASELINE_LOCALE) {
            chain.push(BASELINE_LOCALE.to_owned());
        }
        chain
    }
}

impl Default for Locale {
    fn default() -> Self {
        Self::english()
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical_tag())
    }
}

/// Pre-resolved locale view over a [`LocaleCatalog`] avoiding per-string fallback allocation.
#[derive(Debug, Clone)]
pub struct ResolvedCatalog<'a> {
    resolved_locale: String,
    tables: Vec<&'a BTreeMap<String, String>>,
}

impl<'a> ResolvedCatalog<'a> {
    /// Canonical locale tag selected for this view (e.g. `"ru"` or `"en"`).
    #[must_use]
    pub fn locale_tag(&self) -> &str {
        &self.resolved_locale
    }

    /// Look up a localized string for `key` using the precomputed fallback chain.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&'a str> {
        for table in &self.tables {
            if let Some(val) = table.get(key)
                && !val.trim().is_empty()
            {
                return Some(val.as_str());
            }
        }
        None
    }

    /// Look up a required key, returning an error string if absent from all fallback tables.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic message naming the missing key.
    pub fn require(&self, key: &str) -> Result<&'a str, String> {
        self.get(key).ok_or_else(|| {
            format!(
                "missing required translation key {key:?} for locale {:?}",
                self.resolved_locale
            )
        })
    }
}

/// Embedded key-value translation catalog with deterministic fallback (`lang-REGION` → `lang` → `en`).
#[derive(Debug, Clone, Default)]
pub struct LocaleCatalog {
    tables: BTreeMap<String, BTreeMap<String, String>>,
}

impl LocaleCatalog {
    /// Create an empty catalog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a flat JSON object (`{"key": "Localized text"}`) for `locale_tag`.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if `json_str` is not a valid JSON string map.
    pub fn insert_json(
        &mut self,
        locale_tag: &str,
        json_str: &str,
    ) -> Result<(), serde_json::Error> {
        let map: BTreeMap<String, String> = serde_json::from_str(json_str)?;
        let normalized = Locale::parse(locale_tag).canonical_tag();
        self.tables.insert(normalized, map);
        Ok(())
    }

    /// Precompute fallback table references once for `requested`.
    #[must_use]
    pub fn for_locale(&self, requested: &Locale) -> ResolvedCatalog<'_> {
        let chain = requested.fallback_chain();
        let mut resolved_locale = None;
        let mut tables = Vec::with_capacity(chain.len());
        for tag in &chain {
            if let Some(table) = self.tables.get(tag) {
                if resolved_locale.is_none() {
                    resolved_locale = Some(tag.clone());
                }
                tables.push(table);
            }
        }
        ResolvedCatalog {
            resolved_locale: resolved_locale.unwrap_or_else(|| BASELINE_LOCALE.to_owned()),
            tables,
        }
    }

    /// Return the resolved locale tag that exists in this catalog for `requested`.
    #[must_use]
    pub fn resolve_locale(&self, requested: &Locale) -> String {
        for tag in requested.fallback_chain() {
            if self.tables.contains_key(&tag) {
                return tag;
            }
        }
        BASELINE_LOCALE.to_owned()
    }

    /// Look up a localized string for `key` following the fallback chain.
    #[must_use]
    pub fn lookup<'a>(&'a self, requested: &Locale, key: &str) -> Option<&'a str> {
        for tag in requested.fallback_chain() {
            if let Some(val) = self.tables.get(&tag).and_then(|t| t.get(key))
                && !val.trim().is_empty()
            {
                return Some(val.as_str());
            }
        }
        None
    }

    /// List all registered locale tags.
    #[must_use]
    pub fn locales(&self) -> Vec<&str> {
        self.tables.keys().map(String::as_str).collect()
    }

    /// Return the baseline `"en"` key set for conformance checks.
    #[must_use]
    pub fn baseline_keys(&self) -> Vec<&str> {
        self.tables
            .get(BASELINE_LOCALE)
            .map_or_default(|m| m.keys().map(String::as_str).collect())
    }

    /// Verify that `"en"` exists, has non-empty values, and every other registered locale
    /// contains exact non-empty translations for all `"en"` keys without relying on fallback.
    ///
    /// # Errors
    ///
    /// Returns all missing, empty, or extraneous key violations.
    pub fn validate_completeness(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let Some(en) = self.tables.get(BASELINE_LOCALE) else {
            return Err(vec!["missing mandatory \"en\" baseline locale".to_owned()]);
        };
        if en.is_empty() {
            errors.push("\"en\" baseline catalog must not be empty".to_owned());
        }
        for (key, val) in en {
            if key.trim().is_empty() {
                errors.push("\"en\" catalog contains blank key".to_owned());
            }
            if val.trim().is_empty() {
                errors.push(format!("\"en\" catalog key {key:?} has blank value"));
            }
        }
        for (tag, table) in &self.tables {
            if tag == BASELINE_LOCALE {
                continue;
            }
            for key in en.keys() {
                match table.get(key) {
                    None => errors.push(format!("locale {tag:?} missing key {key:?}")),
                    Some(v) if v.trim().is_empty() => {
                        errors.push(format!("locale {tag:?} key {key:?} is blank"));
                    }
                    Some(_) => {}
                }
            }
            for key in table.keys() {
                if !en.contains_key(key) {
                    errors.push(format!("locale {tag:?} has extraneous key {key:?}"));
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_posix_and_bcp47_locales_with_fallback_chain() {
        let loc = Locale::parse("ru_RU.UTF-8");
        assert_eq!(loc.canonical_tag(), "ru-RU");
        assert_eq!(loc.fallback_chain(), vec!["ru-RU", "ru", "en"]);

        let c_loc = Locale::parse("C.UTF-8");
        assert_eq!(c_loc.canonical_tag(), "en");
        assert_eq!(c_loc.fallback_chain(), vec!["en"]);

        let fr_ca = Locale::parse("fr_CA@euro");
        assert_eq!(fr_ca.fallback_chain(), vec!["fr-CA", "fr", "en"]);

        let session = Locale::parse_or_session("", "ru_RU.UTF-8");
        assert_eq!(session.canonical_tag(), "ru-RU");
    }

    #[test]
    fn resolved_catalog_and_completeness_check() {
        let mut cat = LocaleCatalog::new();
        cat.insert_json("en", r#"{"title":"Noise Control","only_en":"Fallback"}"#)
            .expect("en json");
        cat.insert_json("ru", r#"{"title":"Шумоподавление"}"#)
            .expect("ru json");

        let ru_ru = Locale::parse("ru_RU.UTF-8");
        let view = cat.for_locale(&ru_ru);
        assert_eq!(view.locale_tag(), "ru");
        assert_eq!(view.get("title"), Some("Шумоподавление"));
        assert_eq!(view.get("only_en"), Some("Fallback"));

        let unknown = Locale::parse("zz_ZZ");
        let en_view = cat.for_locale(&unknown);
        assert_eq!(en_view.locale_tag(), "en");
        assert_eq!(en_view.get("title"), Some("Noise Control"));

        let errs = cat.validate_completeness().expect_err("ru missing only_en");
        assert!(errs.iter().any(|e| e.contains("only_en")));
    }
}
