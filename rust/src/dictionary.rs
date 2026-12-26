use crate::to_wide_nul;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

const API_HOST: &str = "api.dictionaryapi.dev";
const API_PATH_PREFIX: &str = "/api/v2/entries/en/";
const CACHE_LIMIT: usize = 500;
const MAX_SENSES_PER_POS: usize = 3;
const HTTP_CONNECT_TIMEOUT_MS: i32 = 3000;
const HTTP_IO_TIMEOUT_MS: i32 = 4000;
const MAX_RESPONSE_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sense {
    pub definition: String,
    pub example: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meaning {
    pub part_of_speech: String,
    pub definitions: Vec<Sense>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictEntry {
    pub word: String,
    pub primary: Sense,
    pub primary_pos: String,
    pub meanings: Vec<Meaning>,
    pub total_definitions: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookupError {
    Invalid,
    NotFound,
    Offline,
}

fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{FFFC}')
}

fn is_edge_punctuation(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | '"'
                | '\''
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | '\u{2014}'
                | '\u{2013}'
                | '-'
                | '\u{2018}'
                | '\u{2019}'
                | '\u{201C}'
                | '\u{201D}'
        )
}

/// Normalizes a raw text selection into a clean 1-2 word English lookup candidate,
/// returning `None` for empty strings, newlines, URLs, long phrases, or non-word tokens.
pub fn normalize_word(raw: &str) -> Option<String> {
    let stripped: String = raw.chars().filter(|&c| !is_zero_width(c)).collect();
    let cleaned = stripped.trim();
    if cleaned.is_empty() || cleaned.contains('\r') || cleaned.contains('\n') {
        return None;
    }

    let trimmed = cleaned.trim_matches(is_edge_punctuation);
    let text = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.encode_utf16().count() > 40 {
        return None;
    }

    let lower = text.to_ascii_lowercase();
    if lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("www.")
        || text.chars().any(|c| {
            matches!(
                c,
                '\\' | '/' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '=' | '+' | '`' | '~' | '|'
            )
        })
    {
        return None;
    }

    if text.split(' ').count() > 2 {
        return None;
    }

    let mut chars = text.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '-' | ' ')) {
        return None;
    }

    Some(lower)
}

/// Generates deduplicated inflection stem fallbacks for single-word English queries.
pub fn build_stem_fallbacks(word: &str) -> Vec<String> {
    let len = word.chars().count();
    if word.contains(' ') || len < 4 {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    if let Some(stem) = word.strip_suffix("ies") {
        if len > 4 {
            candidates.push(format!("{stem}y"));
        }
    }
    if let Some(stem) = word.strip_suffix("es") {
        if len > 4 {
            candidates.push(stem.to_string());
        }
    }
    if let Some(stem) = word.strip_suffix('s') {
        if !word.ends_with("ss") {
            candidates.push(stem.to_string());
        }
    }
    if let Some(stem) = word.strip_suffix("ied") {
        if len > 4 {
            candidates.push(format!("{stem}y"));
        }
    }
    if let Some(stem) = word.strip_suffix("ed") {
        if len > 4 {
            candidates.push(stem.to_string());
            if let Some(stem_e) = word.strip_suffix('d') {
                candidates.push(stem_e.to_string());
            }
        }
    }
    if let Some(stem) = word.strip_suffix("ing") {
        if len > 5 {
            candidates.push(stem.to_string());
            candidates.push(format!("{stem}e"));
        }
    }

    let mut unique = Vec::new();
    for candidate in candidates {
        if candidate.chars().count() >= 2 && !unique.contains(&candidate) {
            unique.push(candidate);
        }
    }
    unique
}

fn parse_entry_value(payload: &Value, fallback_word: &str) -> Option<DictEntry> {
    let first = payload.as_array()?.first()?;
    let meanings_arr = first.get("meanings")?.as_array()?;

    let mut meanings = Vec::new();
    let mut total_definitions = 0;

    for m in meanings_arr {
        let part_of_speech = m
            .get("partOfSpeech")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let defs: Vec<Sense> = m
            .get("definitions")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| {
                        let def = d.get("definition").and_then(|v| v.as_str())?.trim();
                        if def.is_empty() {
                            return None;
                        }
                        let example = d
                            .get("example")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        Some(Sense {
                            definition: def.to_string(),
                            example,
                        })
                    })
                    .take(MAX_SENSES_PER_POS)
                    .collect()
            })
            .unwrap_or_default();

        if !defs.is_empty() {
            total_definitions += defs.len();
            meanings.push(Meaning {
                part_of_speech,
                definitions: defs,
            });
        }
    }

    if total_definitions == 0 {
        return None;
    }

    let primary = meanings[0].definitions[0].clone();
    let primary_pos = meanings[0].part_of_speech.clone();
    let word = first
        .get("word")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_word)
        .to_string();

    Some(DictEntry {
        word,
        primary,
        primary_pos,
        meanings,
        total_definitions,
    })
}

/// Parses a `dictionaryapi.dev` JSON response array into a `DictEntry`, capping senses
/// per part of speech to `MAX_SENSES_PER_POS` (3) and omitting phonetics/audio fields.
pub fn parse_entry(json: &str, fallback_word: &str) -> Option<DictEntry> {
    let payload: Value = serde_json::from_str(json).ok()?;
    parse_entry_value(&payload, fallback_word)
}

enum FetchOutcome {
    Ok(String),
    NotFound,
    Offline,
}

fn percent_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(char::from_digit((b >> 4) as u32, 16).unwrap().to_ascii_uppercase());
            out.push(char::from_digit((b & 0x0F) as u32, 16).unwrap().to_ascii_uppercase());
        }
    }
    out
}

fn append_bounded_chunk(body: &mut Vec<u8>, chunk: &[u8], limit: usize) -> bool {
    if body.len().saturating_add(chunk.len()) > limit {
        return false;
    }
    body.extend_from_slice(chunk);
    true
}

struct WinHttpHandle(*mut core::ffi::c_void);

impl WinHttpHandle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn open_winhttp_session() -> Option<WinHttpHandle> {
    let agent_w = to_wide_nul("Oz-Complex-Word-Translator/1.0");
    let session = WinHttpHandle::new(unsafe {
        WinHttpOpen(
            PCWSTR(agent_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    })
    .or_else(|| {
        WinHttpHandle::new(unsafe {
            WinHttpOpen(
                PCWSTR(agent_w.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        })
    })?;

    if unsafe {
        WinHttpSetTimeouts(
            session.0,
            HTTP_CONNECT_TIMEOUT_MS,
            HTTP_CONNECT_TIMEOUT_MS,
            HTTP_IO_TIMEOUT_MS,
            HTTP_IO_TIMEOUT_MS,
        )
    }
    .is_err()
    {
        return None;
    }

    Some(session)
}

fn fetch_word_winhttp_with_session(session_raw: *mut core::ffi::c_void, word: &str) -> FetchOutcome {
    let host_w = to_wide_nul(API_HOST);
    let Some(connect) =
        WinHttpHandle::new(unsafe { WinHttpConnect(session_raw, PCWSTR(host_w.as_ptr()), 443, 0) })
    else {
        return FetchOutcome::Offline;
    };

    let verb_w = to_wide_nul("GET");
    let path = format!("{API_PATH_PREFIX}{}", percent_encode_component(word));
    let path_w = to_wide_nul(&path);
    let Some(request) = WinHttpHandle::new(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    }) else {
        return FetchOutcome::Offline;
    };

    if unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }.is_err() {
        return FetchOutcome::Offline;
    }
    if unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }.is_err() {
        return FetchOutcome::Offline;
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
    let mut index: u32 = 0;
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut core::ffi::c_void),
            &mut status_size,
            &mut index,
        )
    }
    .is_err()
    {
        return FetchOutcome::Offline;
    }

    if status_code == 404 {
        return FetchOutcome::NotFound;
    }
    if !(200..300).contains(&status_code) {
        return FetchOutcome::Offline;
    }

    let mut body = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut bytes_read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                buf.len() as u32,
                &mut bytes_read,
            )
        }
        .is_err()
        {
            return FetchOutcome::Offline;
        }
        if bytes_read == 0 {
            break;
        }
        if !append_bounded_chunk(&mut body, &buf[..bytes_read as usize], MAX_RESPONSE_BYTES) {
            return FetchOutcome::Offline;
        }
    }

    match String::from_utf8(body) {
        Ok(text) => FetchOutcome::Ok(text),
        Err(_) => FetchOutcome::Offline,
    }
}

/// Stateful dictionary lookup client with bounded 500-entry FIFO cache and WinHTTP transport.
pub struct DictionaryClient {
    cache: HashMap<String, Result<DictEntry, LookupError>>,
    order: VecDeque<String>,
    session: Option<WinHttpHandle>,
}

impl DictionaryClient {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            order: VecDeque::new(),
            session: None,
        }
    }

    fn cache_insert(&mut self, key: String, value: Result<DictEntry, LookupError>) {
        if matches!(value, Err(LookupError::Offline)) {
            return;
        }
        if !self.cache.contains_key(&key) {
            if self.order.len() >= CACHE_LIMIT {
                if let Some(oldest) = self.order.pop_front() {
                    self.cache.remove(&oldest);
                }
            }
            self.order.push_back(key.clone());
        }
        self.cache.insert(key, value);
    }

    fn lookup_with<F>(&mut self, raw: &str, mut fetcher: F) -> Result<DictEntry, LookupError>
    where
        F: FnMut(&str) -> FetchOutcome,
    {
        let Some(word) = normalize_word(raw) else {
            return Err(LookupError::Invalid);
        };

        if let Some(cached) = self.cache.get(&word) {
            return cached.clone();
        }

        let body = match fetcher(&word) {
            FetchOutcome::Ok(body) => Some(body),
            FetchOutcome::Offline => return Err(LookupError::Offline),
            FetchOutcome::NotFound => {
                let mut stem_body = None;
                for stem in build_stem_fallbacks(&word) {
                    match fetcher(&stem) {
                        FetchOutcome::Ok(body) => {
                            stem_body = Some(body);
                            break;
                        }
                        FetchOutcome::NotFound => continue,
                        FetchOutcome::Offline => return Err(LookupError::Offline),
                    }
                }
                stem_body
            }
        };

        let Some(body) = body else {
            self.cache_insert(word, Err(LookupError::NotFound));
            return Err(LookupError::NotFound);
        };

        let Ok(payload) = serde_json::from_str::<Value>(&body) else {
            return Err(LookupError::Offline);
        };

        match parse_entry_value(&payload, &word) {
            Some(entry) => {
                self.cache_insert(word, Ok(entry.clone()));
                Ok(entry)
            }
            None => {
                self.cache_insert(word, Err(LookupError::NotFound));
                Err(LookupError::NotFound)
            }
        }
    }

    /// Looks up a raw selection against `dictionaryapi.dev` with caching and stem fallbacks.
    pub fn lookup(&mut self, raw: &str) -> Result<DictEntry, LookupError> {
        if self.session.is_none() {
            self.session = open_winhttp_session();
        }
        let Some(session_raw) = self.session.as_ref().map(|s| s.0) else {
            return if normalize_word(raw).is_some() {
                Err(LookupError::Offline)
            } else {
                Err(LookupError::Invalid)
            };
        };
        // Temporarily take session out so the closure does not borrow `self`.
        let session = self.session.take();
        let res = self.lookup_with(raw, |w| fetch_word_winhttp_with_session(session_raw, w));
        self.session = session;
        res
    }
}

impl Default for DictionaryClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_word_strips_quotes_zero_width_and_trailing_newline() {
        assert_eq!(
            normalize_word("\u{201C}ephemeral\u{201D}\u{00A0}\r\n"),
            Some("ephemeral".to_string())
        );
        assert_eq!(
            normalize_word("\u{200B}\u{FEFF}  (Serendipity)! \u{200D}"),
            Some("serendipity".to_string())
        );
        assert_eq!(normalize_word("two words\n"), Some("two words".to_string()));
        assert_eq!(
            normalize_word("well-known\u{2014}"),
            Some("well-known".to_string())
        );
        assert_eq!(normalize_word("don't"), Some("don't".to_string()));
        assert_eq!(normalize_word("foo\nbar"), None);
        assert_eq!(normalize_word("foo\rbar"), None);
        assert_eq!(normalize_word("https://example.com"), None);
        assert_eq!(normalize_word("www.example.com"), None);
        assert_eq!(normalize_word("one two three"), None);
        assert_eq!(normalize_word("   "), None);
        assert_eq!(normalize_word(&"a".repeat(41)), None);
    }

    #[test]
    fn stem_fallbacks_cover_inflections() {
        let running = build_stem_fallbacks("running");
        assert!(running.contains(&"runn".to_string()));
        assert!(running.contains(&"runne".to_string()));

        let studies = build_stem_fallbacks("studies");
        assert!(studies.contains(&"study".to_string()));

        let cats = build_stem_fallbacks("cats");
        assert!(cats.contains(&"cat".to_string()));

        let walked = build_stem_fallbacks("walked");
        assert!(walked.contains(&"walk".to_string()));
        assert!(walked.contains(&"walke".to_string()));

        assert!(build_stem_fallbacks("two words").is_empty());
        assert!(build_stem_fallbacks("cat").is_empty());
        assert!(!build_stem_fallbacks("glass").contains(&"glas".to_string()));
    }

    #[test]
    fn parse_entry_caps_senses_and_strips_phonetics() {
        let json = r#"[
            {
                "word": "ephemeral",
                "phonetic": "/ɪˈfɛm.ə.ɹəl/",
                "phonetics": [{"text": "/ɪˈfɛm.ə.ɹəl/", "audio": "https://example.com/a.mp3"}],
                "meanings": [
                    {
                        "partOfSpeech": "adjective",
                        "definitions": [
                            {"definition": "  Lasting for a very short time.  ", "example": "  ephemeral pleasures  "},
                            {"definition": "   "},
                            {"definition": "Short-lived.", "example": ""},
                            {"definition": "Transitory."},
                            {"definition": "Fourth sense should be dropped."}
                        ]
                    },
                    {
                        "partOfSpeech": "noun",
                        "definitions": [
                            {"definition": "An ephemeral plant."}
                        ]
                    }
                ]
            }
        ]"#;

        let entry = parse_entry(json, "fallback").expect("should parse entry");
        assert_eq!(entry.word, "ephemeral");
        assert_eq!(entry.primary_pos, "adjective");
        assert_eq!(
            entry.primary,
            Sense {
                definition: "Lasting for a very short time.".to_string(),
                example: Some("ephemeral pleasures".to_string()),
            }
        );
        assert_eq!(entry.meanings.len(), 2);
        assert_eq!(entry.meanings[0].part_of_speech, "adjective");
        assert_eq!(entry.meanings[0].definitions.len(), 3);
        assert_eq!(entry.meanings[0].definitions[1].example, None);
        assert_eq!(entry.meanings[1].definitions.len(), 1);
        assert_eq!(entry.total_definitions, 4);

        assert_eq!(parse_entry("[]", "word"), None);
        assert_eq!(parse_entry(r#"[{"word":"x","meanings":[]}]"#, "x"), None);
    }

    #[test]
    fn cache_evicts_oldest_over_500() {
        let mut client = DictionaryClient::new();
        for i in 0..501 {
            let key = format!("word{i}");
            client.cache_insert(key, Err(LookupError::NotFound));
        }
        assert_eq!(client.cache.len(), 500);
        assert_eq!(client.order.len(), 500);
        assert!(!client.cache.contains_key("word0"));
        assert!(client.cache.contains_key("word1"));
        assert!(client.cache.contains_key("word500"));

        // Offline is never cached
        client.cache_insert("offline_word".to_string(), Err(LookupError::Offline));
        assert!(!client.cache.contains_key("offline_word"));
    }

    #[test]
    fn lookup_uses_stem_fallback_and_cache_rules() {
        let mut client = DictionaryClient::new();
        let mut calls = Vec::new();
        let study_json = r#"[{"word":"study","meanings":[{"partOfSpeech":"noun","definitions":[{"definition":"Devotion of time and attention."}]}]}]"#;

        let res = client.lookup_with("  Studies! ", |q| {
            calls.push(q.to_string());
            if q == "study" {
                FetchOutcome::Ok(study_json.to_string())
            } else {
                FetchOutcome::NotFound
            }
        });
        assert_eq!(calls, vec!["studies", "study"]);
        assert_eq!(res.as_ref().expect("stem hit").word, "study");

        // Second lookup hits cache without invoking fetcher
        calls.clear();
        let cached = client.lookup_with("studies", |_| {
            calls.push("unexpected".to_string());
            FetchOutcome::Offline
        });
        assert!(calls.is_empty());
        assert_eq!(cached.expect("cached hit").word, "study");

        // Offline is not cached
        let mut offline_calls = 0;
        let off = client.lookup_with("ephemeral", |_| {
            offline_calls += 1;
            FetchOutcome::Offline
        });
        assert_eq!(off, Err(LookupError::Offline));
        assert_eq!(offline_calls, 1);

        let retry = client.lookup_with("ephemeral", |_| {
            offline_calls += 1;
            FetchOutcome::NotFound
        });
        assert_eq!(retry, Err(LookupError::NotFound));
        assert_eq!(offline_calls, 2);

        // Invalid input returns Invalid without hitting fetcher
        let inv = client.lookup_with("https://example.com", |_| {
            panic!("fetcher should not be called for invalid input");
        });
        assert_eq!(inv, Err(LookupError::Invalid));
    }

    #[test]
    fn percent_encode_encodes_spaces_for_two_word_queries() {
        assert_eq!(percent_encode_component("ice cream"), "ice%20cream");
        assert_eq!(percent_encode_component("don't"), "don't");
        assert_eq!(percent_encode_component("well-known"), "well-known");
    }

    #[test]
    fn response_body_cap_rejects_oversized_payloads() {
        let mut body = Vec::new();
        assert!(append_bounded_chunk(&mut body, &[1u8; 6], 10));
        assert!(append_bounded_chunk(&mut body, &[2u8; 4], 10));
        assert!(!append_bounded_chunk(&mut body, &[3u8; 1], 10));
        assert_eq!(body.len(), 10);
    }

    #[test]
    #[ignore = "requires live network"]
    fn live_winhttp_lookup_returns_definition_and_not_found() {
        let mut client = DictionaryClient::new();
        let hit = client.lookup("ephemeral").expect("live dictionary lookup should succeed");
        assert_eq!(hit.word, "ephemeral");
        assert!(!hit.primary.definition.is_empty());

        let miss = client.lookup("zzzznotarealwordxxxx");
        assert_eq!(miss, Err(LookupError::NotFound));
    }
}
