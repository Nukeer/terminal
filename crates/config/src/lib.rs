//! Configuration file (`contracts/config.md`).
//!
//! Rules: a missing file means defaults with no warning; an invalid file or an out-of-range
//! value falls back to the default for the bad key and produces one human-readable warning,
//! shown by the app in the notice line (`ux-design.md`). Loading never fails.
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const FONT_SIZE_RANGE: (f32, f32) = (6.0, 72.0);
pub const SCROLLBACK_MAX: usize = 1_000_000;
pub const SCHEMES: &[&str] = &["default-dark", "default-light"];

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub font_family: String,
    pub font_size: f32,
    pub color_scheme: String,
    pub scrollback_lines: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            font_family: default_font_family().to_string(),
            font_size: 13.0,
            color_scheme: "default-dark".to_string(),
            scrollback_lines: 10_000,
        }
    }
}

fn default_font_family() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

/// Result of loading: always a usable config, plus what was wrong with the file (if anything).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Loaded {
    pub config: Config,
    pub warnings: Vec<String>,
}

/// Per-OS location of `config.toml` (`contracts/config.md`). `None` if no home is known.
pub fn default_path() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = if cfg!(windows) {
        env("APPDATA")?
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
    };
    Some(dir.join("term").join("config.toml"))
}

/// Load from `path`. Missing file → defaults, no warning.
pub fn load(path: &Path) -> Loaded {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text, &path.display().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::default(),
        Err(e) => Loaded {
            config: Config::default(),
            warnings: vec![format!(
                "{}: cannot read ({e}); using defaults",
                path.display()
            )],
        },
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawFile {
    font: RawFont,
    colors: RawColors,
    scrollback: RawScrollback,
    #[serde(flatten)]
    unknown: toml::Table,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawFont {
    family: Option<toml::Value>,
    size: Option<toml::Value>,
    #[serde(flatten)]
    unknown: toml::Table,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawColors {
    scheme: Option<toml::Value>,
    #[serde(flatten)]
    unknown: toml::Table,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawScrollback {
    lines: Option<toml::Value>,
    #[serde(flatten)]
    unknown: toml::Table,
}

/// Parse config text. `origin` names the file in warnings.
pub fn parse(text: &str, origin: &str) -> Loaded {
    let mut out = Loaded::default();
    let raw: RawFile = match toml::from_str(text) {
        Ok(r) => r,
        Err(e) => {
            let msg = e.message().trim().to_string();
            let line = e
                .span()
                .map(|s| text[..s.start.min(text.len())].lines().count().max(1));
            out.warnings.push(match line {
                Some(l) => format!("{origin} line {l}: {msg}; using defaults"),
                None => format!("{origin}: {msg}; using defaults"),
            });
            return out;
        }
    };
    let mut warn = |w: String| out.warnings.push(format!("{origin}: {w}"));

    for key in raw.unknown.keys() {
        warn(format!("unknown section or key '{key}' ignored"));
    }
    for (section, table) in [
        ("font", &raw.font.unknown),
        ("colors", &raw.colors.unknown),
        ("scrollback", &raw.scrollback.unknown),
    ] {
        for key in table.keys() {
            warn(format!("unknown key '{section}.{key}' ignored"));
        }
    }

    let d = Config::default();
    if let Some(v) = raw.font.family {
        match v.as_str() {
            Some(s) if !s.trim().is_empty() => out.config.font_family = s.trim().to_string(),
            _ => warn(format!(
                "font.family must be a non-empty string, using '{}'",
                d.font_family
            )),
        }
    }
    if let Some(v) = raw.font.size {
        let n = v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
        match n {
            Some(n) if (FONT_SIZE_RANGE.0 as f64..=FONT_SIZE_RANGE.1 as f64).contains(&n) => {
                out.config.font_size = n as f32
            }
            _ => warn(format!(
                "font.size {v} out of range {}–{}, using {}",
                FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1, d.font_size
            )),
        }
    }
    if let Some(v) = raw.colors.scheme {
        match v.as_str() {
            Some(s) if SCHEMES.contains(&s) => out.config.color_scheme = s.to_string(),
            _ => warn(format!(
                "colors.scheme {v} unknown (known: {}), using '{}'",
                SCHEMES.join(", "),
                d.color_scheme
            )),
        }
    }
    if let Some(v) = raw.scrollback.lines {
        match v.as_integer() {
            Some(n) if (0..=SCROLLBACK_MAX as i64).contains(&n) => {
                out.config.scrollback_lines = n as usize
            }
            _ => warn(format!(
                "scrollback.lines {v} out of range 0–{SCROLLBACK_MAX}, using {}",
                d.scrollback_lines
            )),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults_without_warning() {
        let l = load(Path::new("this/file/does/not/exist.toml"));
        assert_eq!(l, Loaded::default());
    }

    #[test]
    fn table_of_cases() {
        // (input, expected config tweak, expected number of warnings)
        type Tweak = fn(&mut Config);
        let cases: &[(&str, Tweak, usize)] = &[
            ("", |_| {}, 0),
            ("[font]\nsize = 16", |c| c.font_size = 16.0, 0),
            ("[font]\nsize = 16.5", |c| c.font_size = 16.5, 0),
            (
                "[font]\nfamily = \"Iosevka\"",
                |c| c.font_family = "Iosevka".into(),
                0,
            ),
            ("[font]\nsize = 200", |_| {}, 1),
            ("[font]\nsize = \"big\"", |_| {}, 1),
            ("[font]\nfamily = \"  \"", |_| {}, 1),
            (
                "[colors]\nscheme = \"default-light\"",
                |c| c.color_scheme = "default-light".into(),
                0,
            ),
            ("[colors]\nscheme = \"neon\"", |_| {}, 1),
            ("[scrollback]\nlines = 0", |c| c.scrollback_lines = 0, 0),
            ("[scrollback]\nlines = -1", |_| {}, 1),
            ("[scrollback]\nlines = 2000000", |_| {}, 1),
            ("[font]\nsize = 14\nbogus = 1", |c| c.font_size = 14.0, 1),
            ("[keys]\nx = 1", |_| {}, 1),
            (
                "[font]\nsize = 200\n[scrollback]\nlines = 500",
                |c| c.scrollback_lines = 500,
                1,
            ),
        ];
        for (input, tweak, n_warnings) in cases {
            let mut expected = Config::default();
            tweak(&mut expected);
            let l = parse(input, "config.toml");
            assert_eq!(l.config, expected, "input {input:?}");
            assert_eq!(
                l.warnings.len(),
                *n_warnings,
                "input {input:?}: {:?}",
                l.warnings
            );
        }
    }

    #[test]
    fn syntax_error_names_the_line_and_falls_back() {
        let l = parse("[font]\nsize = 13\nfamily = \n", "config.toml");
        assert_eq!(l.config, Config::default());
        assert_eq!(l.warnings.len(), 1);
        assert!(
            l.warnings[0].starts_with("config.toml line 3:"),
            "{:?}",
            l.warnings
        );
    }

    #[test]
    fn out_of_range_warning_matches_ux_wording() {
        let l = parse("[font]\nsize = 200", "config.toml");
        assert_eq!(
            l.warnings,
            vec!["config.toml: font.size 200 out of range 6–72, using 13"]
        );
    }
}
