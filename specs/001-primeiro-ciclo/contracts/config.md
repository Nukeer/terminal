# Contract — config file

Location: `%APPDATA%\term\config.toml` (Windows), `$XDG_CONFIG_HOME/term/config.toml`
(Linux, default `~/.config`), `~/Library/Application Support/term/config.toml` (macOS).

```toml
[font]
family = "Cascadia Mono"   # default per OS: Cascadia Mono / DejaVu Sans Mono / Menlo
size = 13.0                # points, 6.0–72.0

[colors]
scheme = "default-dark"    # built-in name; custom tables are a later cycle

[scrollback]
lines = 10000              # 0–1_000_000
```

Missing file → defaults, no warning. Invalid file or out-of-range value → defaults for the
bad keys and a one-line warning drawn in the first row of the window (see `ux-design.md`).
Unknown keys → warning, ignored.
