use crate::to_wide_nul;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

pub const SIZES: [u32; 3] = [75, 105, 145];

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "Oz Complex Word Translator";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MobKind {
    #[default]
    Bee,
    Axolotl,
    Raven,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextBoxStyle {
    #[default]
    Auto,
    Scroll,
    Bubble,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mob: MobKind,
    pub pet_size: u32,
    pub auto_walk: bool,
    pub walk_speed: f64,
    pub idle_sleep_min: u32,
    pub open_at_login: bool,
    pub auto_explain: bool,
    pub text_box_style: TextBoxStyle,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mob: MobKind::Bee,
            pet_size: 105,
            auto_walk: true,
            walk_speed: 1.0,
            idle_sleep_min: 5,
            open_at_login: false,
            auto_explain: true,
            text_box_style: TextBoxStyle::Auto,
        }
    }
}

fn migrate_pet_size(raw: u32) -> u32 {
    match raw {
        150 | 44 => SIZES[0],
        210 | 60 => SIZES[1],
        290 | 84 => SIZES[2],
        s if SIZES.contains(&s) => s,
        _ => Settings::default().pet_size,
    }
}

fn json_to_u32(v: &serde_json::Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        u32::try_from(n).ok()
    } else if let Some(f) = v.as_f64() {
        if f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= u32::MAX as f64 {
            Some(f as u32)
        } else {
            None
        }
    } else {
        None
    }
}

pub fn parse_settings(json: &str) -> Settings {
    let mut settings = Settings::default();
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return settings;
    };

    if let Some(v) = map.get("mob") {
        settings.mob = serde_json::from_value::<MobKind>(v.clone()).unwrap_or(MobKind::Bee);
    }
    if let Some(v) = map.get("petSize") {
        if let Some(size) = json_to_u32(v) {
            settings.pet_size = migrate_pet_size(size);
        }
    }
    if let Some(v) = map.get("autoWalk").and_then(|v| v.as_bool()) {
        settings.auto_walk = v;
    }
    if let Some(v) = map
        .get("walkSpeed")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
    {
        settings.walk_speed = v.clamp(0.1, 5.0);
    }
    if let Some(v) = map.get("idleSleepMin").and_then(json_to_u32) {
        settings.idle_sleep_min = v;
    }
    if let Some(v) = map.get("openAtLogin").and_then(|v| v.as_bool()) {
        settings.open_at_login = v;
    }
    if let Some(v) = map.get("autoExplain").and_then(|v| v.as_bool()) {
        settings.auto_explain = v;
    }
    if let Some(v) = map.get("textBoxStyle") {
        settings.text_box_style =
            serde_json::from_value::<TextBoxStyle>(v.clone()).unwrap_or(TextBoxStyle::Auto);
    }

    settings
}

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|v| !v.is_empty())
                .map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("minecraft_pet_v2").join("settings.json")
}

fn load_settings_from(path: &Path) -> Settings {
    std::fs::read_to_string(path)
        .map(|raw| parse_settings(&raw))
        .unwrap_or_default()
}

fn save_settings_to(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub fn load_settings() -> Settings {
    load_settings_from(&settings_path())
}

pub fn save_settings(s: &Settings) -> std::io::Result<()> {
    save_settings_to(&settings_path(), s)
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn win32_result(err: WIN32_ERROR) -> std::io::Result<()> {
    if err == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(err.0 as i32))
    }
}

fn set_run_entry(
    subkey: &str,
    value_name: &str,
    enabled: bool,
    exe_path: &Path,
) -> std::io::Result<()> {
    let subkey_w = to_wide_nul(subkey);
    let value_w = to_wide_nul(value_name);

    if enabled {
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        win32_result(err)?;
        let _guard = RegKey(hkey);

        let cmd = format!("\"{}\"", exe_path.to_string_lossy());
        let data_w = to_wide_nul(&cmd);
        let bytes = unsafe {
            std::slice::from_raw_parts(
                data_w.as_ptr() as *const u8,
                data_w.len() * std::mem::size_of::<u16>(),
            )
        };
        let err = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            )
        };
        win32_result(err)
    } else {
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if err == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        win32_result(err)?;
        let _guard = RegKey(hkey);

        let err = unsafe { RegDeleteValueW(hkey, PCWSTR(value_w.as_ptr())) };
        if err == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        win32_result(err)
    }
}

pub fn set_open_at_login(enabled: bool, exe_path: &Path) -> std::io::Result<()> {
    set_run_entry(RUN_SUBKEY, RUN_VALUE_NAME, enabled, exe_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegDeleteKeyW, RegQueryValueExW, KEY_QUERY_VALUE};

    #[test]
    fn settings_defaults_on_corrupt_json() {
        let s = parse_settings("{broken");
        assert_eq!(s.mob, MobKind::Bee);
        assert_eq!(s.pet_size, 105);
        assert!(s.auto_walk);
        assert_eq!(s.walk_speed, 1.0);
        assert_eq!(s.idle_sleep_min, 5);
        assert!(!s.open_at_login);
        assert!(s.auto_explain);
        assert_eq!(s.text_box_style, TextBoxStyle::Auto);
    }

    #[test]
    fn settings_migrates_legacy_pet_sizes() {
        let cases = [
            (150, 75),
            (210, 105),
            (290, 145),
            (44, 75),
            (60, 105),
            (84, 145),
            (999, 105),
            (75, 75),
            (105, 105),
            (145, 145),
        ];
        for (input, expected) in cases {
            let json = format!(r#"{{"petSize": {}}}"#, input);
            let parsed = parse_settings(&json);
            assert_eq!(parsed.pet_size, expected, "legacy size {input}");
        }
    }

    #[test]
    fn settings_round_trip_camel_case_json() {
        let original = Settings {
            mob: MobKind::Raven,
            pet_size: 145,
            auto_walk: false,
            walk_speed: 1.5,
            idle_sleep_min: 10,
            open_at_login: true,
            auto_explain: false,
            text_box_style: TextBoxStyle::Scroll,
        };
        let json = serde_json::to_string_pretty(&original).expect("serialize settings");
        for key in [
            "\"mob\"",
            "\"petSize\"",
            "\"autoWalk\"",
            "\"walkSpeed\"",
            "\"idleSleepMin\"",
            "\"openAtLogin\"",
            "\"autoExplain\"",
            "\"textBoxStyle\"",
        ] {
            assert!(json.contains(key), "missing key {key} in {json}");
        }
        let round_tripped = parse_settings(&json);
        assert_eq!(round_tripped, original);

        let unknown = parse_settings(
            r#"{"mob": "creeper", "textBoxStyle": "tooltip", "autoWalk": false}"#,
        );
        assert_eq!(unknown.mob, MobKind::Bee);
        assert_eq!(unknown.text_box_style, TextBoxStyle::Auto);
        assert!(!unknown.auto_walk);
    }

    #[test]
    fn settings_path_targets_minecraft_pet_v2() {
        let path = settings_path();
        assert_eq!(
            path.file_name().and_then(|s| s.to_str()),
            Some("settings.json")
        );
        assert_eq!(
            path.parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str()),
            Some("minecraft_pet_v2")
        );
    }

    #[test]
    fn registry_run_entry_writes_and_deletes() {
        let subkey = format!("Software\\OzComplexWordTranslatorTest_{}", std::process::id());
        let exe = PathBuf::from(r"C:\Program Files\Oz\oz.exe");

        set_run_entry(&subkey, RUN_VALUE_NAME, true, &exe).expect("enable run entry");

        let subkey_w = to_wide_nul(&subkey);
        let value_w = to_wide_nul(RUN_VALUE_NAME);
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        assert_eq!(err, ERROR_SUCCESS);
        let guard = RegKey(hkey);

        let mut buf = vec![0u8; 512];
        let mut len = buf.len() as u32;
        let err = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(value_w.as_ptr()),
                None,
                None,
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
        };
        assert_eq!(err, ERROR_SUCCESS);
        let u16_len = (len as usize) / 2;
        let wide: Vec<u16> = buf[..u16_len * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let text = String::from_utf16_lossy(&wide)
            .trim_end_matches('\0')
            .to_string();
        assert_eq!(text, r#""C:\Program Files\Oz\oz.exe""#);
        drop(guard);

        set_run_entry(&subkey, RUN_VALUE_NAME, false, &exe).expect("disable run entry");
        // Idempotent second disable
        set_run_entry(&subkey, RUN_VALUE_NAME, false, &exe).expect("second disable run entry");

        let err = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr())) };
        assert_eq!(err, ERROR_SUCCESS);
    }

    #[test]
    fn settings_disk_round_trip_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!(
            "oz_settings_test_{}",
            std::process::id()
        ));
        let file = dir.join("minecraft_pet_v2").join("settings.json");
        let _ = std::fs::remove_dir_all(&dir);

        // Missing file yields defaults
        assert_eq!(load_settings_from(&file), Settings::default());

        let custom = Settings {
            mob: MobKind::Axolotl,
            pet_size: 75,
            auto_walk: false,
            walk_speed: 1.25,
            idle_sleep_min: 15,
            open_at_login: true,
            auto_explain: false,
            text_box_style: TextBoxStyle::Bubble,
        };
        save_settings_to(&file, &custom).expect("save settings");
        assert_eq!(load_settings_from(&file), custom);

        let updated = Settings {
            mob: MobKind::Raven,
            pet_size: 145,
            walk_speed: 2.0,
            ..custom
        };
        save_settings_to(&file, &updated).expect("overwrite settings atomically");
        assert_eq!(load_settings_from(&file), updated);
        let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
        assert!(!tmp.exists(), "temp file should be renamed away after save");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_clamps_walk_speed_to_safe_range() {
        assert_eq!(parse_settings(r#"{"walkSpeed": 0.0}"#).walk_speed, 0.1);
        assert_eq!(parse_settings(r#"{"walkSpeed": -3.0}"#).walk_speed, 0.1);
        assert_eq!(parse_settings(r#"{"walkSpeed": 99.0}"#).walk_speed, 5.0);
        assert_eq!(parse_settings(r#"{"walkSpeed": 1.5}"#).walk_speed, 1.5);
    }
}
