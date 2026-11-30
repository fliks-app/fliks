//! Language tag normalisation (identical to the client's `normalizeLangCode`) and `APP_LANGUAGES`.
use serde::Serialize;

/// Codes folded after the ISO 639-2 to 639-1 step: deprecated tags, macro-language forms, Norwegian.
const FOLDED: [(&str, &str); 17] = [
    ("iw", "he"),
    ("in", "id"),
    ("ji", "yi"),
    ("mo", "ro"),
    ("jw", "jv"),
    ("tw", "ak"),
    ("nb", "no"),
    ("nn", "no"),
    ("cmn", "zh"),
    ("arb", "ar"),
    ("twi", "ak"),
    ("scc", "sr"),
    ("scr", "hr"),
    ("hbs-hrv", "hr"),
    ("hbs-srp", "sr"),
    ("hbs-bos", "bs"),
    ("ms-ind", "id"),
];

fn folded(code: &str) -> Option<&'static str> {
    FOLDED.iter().find(|(k, _)| *k == code).map(|(_, v)| *v)
}

/// Canonical language tag: lower-case ISO 639-1 when there is one, region/script dropped, `und` if empty.
pub fn normalize_language_code(lang: Option<&str>) -> String {
    let lower = crate::js::trim(lang.unwrap_or("")).to_lowercase();
    let mut parts = lower.split(['-', '_']);
    let primary = parts.next().unwrap_or("");
    if primary.is_empty() {
        return "und".into();
    }
    if let Some(m) = parts.next().and_then(|s| folded(&format!("{primary}-{s}"))) {
        return m.into();
    }
    let iso1 = ISO_639_2_TO_1
        .binary_search_by_key(&primary, |(k, _)| k)
        .map_or(primary, |i| ISO_639_2_TO_1[i].1);
    folded(iso1).unwrap_or(iso1).into()
}

/// An ISO 639-2 code for a canonical 639-1 code, none when it has no 639-2 entry.
pub fn iso639_2(code: &str) -> Option<&'static str> {
    ISO_639_2_TO_1
        .iter()
        .find(|(_, v)| *v == code)
        .map(|(k, _)| *k)
}

/// Every bare tag `normalize_language_code` folds into the canonical `code`, `code` first.
pub fn language_aliases(code: &str) -> Vec<&str> {
    let tags = ISO_639_2_TO_1.iter().chain(&FOLDED).map(|(k, _)| *k);
    let folding =
        tags.filter(|k| !k.contains('-') && *k != code && normalize_language_code(Some(k)) == code);
    std::iter::once(code).chain(folding).collect()
}

/// The canonical code of `lang`, none when it is not a language code (`und`, over 8 characters, not alphanumeric).
pub fn parse_language_code(lang: &str) -> Option<String> {
    let code = normalize_language_code(Some(lang));
    (code != "und" && code.len() <= 8 && code.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(code)
}

/// ISO 639-2 (B and T) to 639-1, sorted for binary search.
const ISO_639_2_TO_1: &[(&str, &str)] = &[
    ("aar", "aa"),
    ("abk", "ab"),
    ("afr", "af"),
    ("aka", "ak"),
    ("alb", "sq"),
    ("amh", "am"),
    ("ara", "ar"),
    ("arg", "an"),
    ("arm", "hy"),
    ("asm", "as"),
    ("ava", "av"),
    ("ave", "ae"),
    ("aym", "ay"),
    ("aze", "az"),
    ("bak", "ba"),
    ("bam", "bm"),
    ("baq", "eu"),
    ("bel", "be"),
    ("ben", "bn"),
    ("bis", "bi"),
    ("bod", "bo"),
    ("bos", "bs"),
    ("bre", "br"),
    ("bul", "bg"),
    ("bur", "my"),
    ("cat", "ca"),
    ("ces", "cs"),
    ("cha", "ch"),
    ("che", "ce"),
    ("chi", "zh"),
    ("chu", "cu"),
    ("chv", "cv"),
    ("cor", "kw"),
    ("cos", "co"),
    ("cre", "cr"),
    ("cym", "cy"),
    ("cze", "cs"),
    ("dan", "da"),
    ("deu", "de"),
    ("div", "dv"),
    ("dut", "nl"),
    ("dzo", "dz"),
    ("ell", "el"),
    ("eng", "en"),
    ("epo", "eo"),
    ("est", "et"),
    ("eus", "eu"),
    ("ewe", "ee"),
    ("fao", "fo"),
    ("fas", "fa"),
    ("fij", "fj"),
    ("fin", "fi"),
    ("fra", "fr"),
    ("fre", "fr"),
    ("fry", "fy"),
    ("ful", "ff"),
    ("geo", "ka"),
    ("ger", "de"),
    ("gla", "gd"),
    ("gle", "ga"),
    ("glg", "gl"),
    ("glv", "gv"),
    ("gre", "el"),
    ("grn", "gn"),
    ("guj", "gu"),
    ("hat", "ht"),
    ("hau", "ha"),
    ("heb", "he"),
    ("her", "hz"),
    ("hin", "hi"),
    ("hmo", "ho"),
    ("hrv", "hr"),
    ("hun", "hu"),
    ("hye", "hy"),
    ("ibo", "ig"),
    ("ice", "is"),
    ("ido", "io"),
    ("iii", "ii"),
    ("iku", "iu"),
    ("ile", "ie"),
    ("ina", "ia"),
    ("ind", "id"),
    ("ipk", "ik"),
    ("isl", "is"),
    ("ita", "it"),
    ("jav", "jv"),
    ("jpn", "ja"),
    ("kal", "kl"),
    ("kan", "kn"),
    ("kas", "ks"),
    ("kat", "ka"),
    ("kau", "kr"),
    ("kaz", "kk"),
    ("khm", "km"),
    ("kik", "ki"),
    ("kin", "rw"),
    ("kir", "ky"),
    ("kom", "kv"),
    ("kon", "kg"),
    ("kor", "ko"),
    ("kua", "kj"),
    ("kur", "ku"),
    ("lao", "lo"),
    ("lat", "la"),
    ("lav", "lv"),
    ("lim", "li"),
    ("lin", "ln"),
    ("lit", "lt"),
    ("ltz", "lb"),
    ("lub", "lu"),
    ("lug", "lg"),
    ("mac", "mk"),
    ("mah", "mh"),
    ("mal", "ml"),
    ("mao", "mi"),
    ("mar", "mr"),
    ("may", "ms"),
    ("mkd", "mk"),
    ("mlg", "mg"),
    ("mlt", "mt"),
    ("mon", "mn"),
    ("mri", "mi"),
    ("msa", "ms"),
    ("mya", "my"),
    ("nau", "na"),
    ("nav", "nv"),
    ("nbl", "nr"),
    ("nde", "nd"),
    ("ndo", "ng"),
    ("nep", "ne"),
    ("nld", "nl"),
    ("nno", "nn"),
    ("nob", "nb"),
    ("nor", "no"),
    ("nya", "ny"),
    ("oci", "oc"),
    ("oji", "oj"),
    ("ori", "or"),
    ("orm", "om"),
    ("oss", "os"),
    ("pan", "pa"),
    ("per", "fa"),
    ("pli", "pi"),
    ("pol", "pl"),
    ("por", "pt"),
    ("pus", "ps"),
    ("que", "qu"),
    ("roh", "rm"),
    ("ron", "ro"),
    ("rum", "ro"),
    ("run", "rn"),
    ("rus", "ru"),
    ("sag", "sg"),
    ("san", "sa"),
    ("sin", "si"),
    ("slk", "sk"),
    ("slo", "sk"),
    ("slv", "sl"),
    ("sme", "se"),
    ("smo", "sm"),
    ("sna", "sn"),
    ("snd", "sd"),
    ("som", "so"),
    ("sot", "st"),
    ("spa", "es"),
    ("sqi", "sq"),
    ("srd", "sc"),
    ("srp", "sr"),
    ("ssw", "ss"),
    ("sun", "su"),
    ("swa", "sw"),
    ("swe", "sv"),
    ("tah", "ty"),
    ("tam", "ta"),
    ("tat", "tt"),
    ("tel", "te"),
    ("tgk", "tg"),
    ("tgl", "tl"),
    ("tha", "th"),
    ("tib", "bo"),
    ("tir", "ti"),
    ("ton", "to"),
    ("tsn", "tn"),
    ("tso", "ts"),
    ("tuk", "tk"),
    ("tur", "tr"),
    ("twi", "tw"),
    ("uig", "ug"),
    ("ukr", "uk"),
    ("urd", "ur"),
    ("uzb", "uz"),
    ("ven", "ve"),
    ("vie", "vi"),
    ("vol", "vo"),
    ("wel", "cy"),
    ("wln", "wa"),
    ("wol", "wo"),
    ("xho", "xh"),
    ("yid", "yi"),
    ("yor", "yo"),
    ("zha", "za"),
    ("zho", "zh"),
    ("zul", "zu"),
];

/// A release/profile language (`GET /api/profiles/language-definitions` row).
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLanguage {
    pub id: u32,
    pub name: &'static str,
    pub iso_code: &'static str,
    #[serde(rename = "iso639_2", skip_serializing_if = "Option::is_none")]
    pub iso639_2: Option<&'static [&'static str]>,
}

const fn lang(
    id: u32,
    name: &'static str,
    iso_code: &'static str,
    iso639_2: Option<&'static [&'static str]>,
) -> AppLanguage {
    AppLanguage {
        id,
        name,
        iso_code,
        iso639_2,
    }
}

pub static APP_LANGUAGES: [AppLanguage; 38] = [
    lang(1, "English", "en", Some(&["eng"])),
    lang(2, "French", "fr", Some(&["fre", "fra"])),
    lang(3, "German", "de", Some(&["ger", "deu"])),
    lang(4, "Spanish", "es", Some(&["spa"])),
    lang(5, "Italian", "it", Some(&["ita"])),
    lang(6, "Portuguese", "pt", Some(&["por"])),
    lang(7, "Japanese", "ja", Some(&["jpn"])),
    lang(8, "Korean", "ko", Some(&["kor"])),
    lang(9, "Chinese", "zh", Some(&["zho", "chi"])),
    lang(10, "Russian", "ru", Some(&["rus"])),
    lang(11, "Arabic", "ar", Some(&["ara"])),
    lang(12, "Dutch", "nl", Some(&["nld", "dut"])),
    lang(13, "Polish", "pl", Some(&["pol"])),
    lang(14, "Turkish", "tr", Some(&["tur"])),
    lang(15, "Swedish", "sv", Some(&["swe"])),
    lang(16, "Danish", "da", Some(&["dan"])),
    lang(17, "Norwegian", "no", Some(&["nor"])),
    lang(18, "Finnish", "fi", Some(&["fin"])),
    lang(19, "Hindi", "hi", Some(&["hin"])),
    lang(20, "Czech", "cs", Some(&["ces", "cze"])),
    lang(21, "Romanian", "ro", Some(&["ron", "rum"])),
    lang(22, "Hungarian", "hu", Some(&["hun"])),
    lang(23, "Thai", "th", Some(&["tha"])),
    lang(24, "Vietnamese", "vi", Some(&["vie"])),
    lang(25, "Hebrew", "he", Some(&["heb"])),
    lang(26, "Greek", "el", Some(&["ell", "gre"])),
    lang(27, "Ukrainian", "uk", Some(&["ukr"])),
    lang(28, "Bulgarian", "bg", Some(&["bul"])),
    lang(29, "Croatian", "hr", Some(&["hrv"])),
    lang(30, "Serbian", "sr", Some(&["srp"])),
    lang(31, "Slovenian", "sl", Some(&["slv"])),
    lang(32, "Slovak", "sk", Some(&["slk", "slo"])),
    lang(33, "Catalan", "ca", Some(&["cat"])),
    lang(34, "Basque", "eu", Some(&["eus", "baq"])),
    lang(35, "Galician", "gl", Some(&["glg"])),
    lang(36, "Indonesian", "id", Some(&["ind"])),
    lang(37, "Malay", "ms", Some(&["msa", "may"])),
    lang(99, "Unknown", "xx", None),
];

pub static ENGLISH_LANGUAGE: &AppLanguage = &APP_LANGUAGES[0];
pub static UNKNOWN_LANGUAGE: &AppLanguage = &APP_LANGUAGES[37];

pub fn app_language_by_iso(iso_code: &str) -> Option<&'static AppLanguage> {
    APP_LANGUAGES.iter().find(|l| l.iso_code == iso_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_are_every_tag_that_normalises_to_the_code() {
        assert_eq!(language_aliases("fr"), ["fr", "fra", "fre"]);
        assert_eq!(language_aliases("he"), ["he", "heb", "iw"]);
        assert!(language_aliases("no").contains(&"nob"));
        for (tag, _) in ISO_639_2_TO_1
            .iter()
            .chain(&FOLDED)
            .filter(|(k, _)| !k.contains('-'))
        {
            let code = normalize_language_code(Some(tag));
            assert!(language_aliases(&code).contains(tag), "{tag} -> {code}");
        }
    }
}
