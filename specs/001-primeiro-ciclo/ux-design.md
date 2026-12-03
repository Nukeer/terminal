# UX design 001 — Walking skeleton window

- **Spec**: `spec.md` · **Date**: 2026-12-01 · **Agent**: `ux-semantics` (drafted by the planning session; human approves)

## Journey(s) served

- `docs/journeys/001-open-and-type.md` — the user opens the terminal, types a command, reads
  its output, scrolls back, copies and pastes text.

## Semantic roles consumed (already catalogued)

None — this is the first screen; the catalogue starts here.

## Roles introduced (new — must be catalogued before use)

| Role | Mandatory anatomy | Why it does not derive from an existing one |
|---|---|---|
| Terminal surface | grid of cells, padding, background | the primary content area; nothing to derive from |
| Cursor | block shape, visible on focus, hollow when window unfocused | marks where input lands |
| Selection | inverted cell colors over a contiguous range | marks what copy will take |
| Notice line | one row overlaying the top of the surface, warning color, dismiss on any key | the only place the app (not the shell) speaks to the user |

## Mandatory states

- [x] **Empty** — shell starting: background plus cursor; no splash screen
- [ ] **Loading** — none beyond the above; first frame must appear < 200 ms after launch target
  (unticked 2026-12-03: nothing measures time to first frame yet — cycle 2 bench metric)
- [x] **Error** — shell failed to start or config invalid: notice line with what happened and
  the path to fix (e.g. `config.toml line 4: size 200 out of range 6–72, using 13`)
- [ ] **No permission** — not applicable (no permission model)

## Accessibility (not a final step)

- [x] Window title reflects the shell-set title (OSC 0/2) or the shell name
- [ ] Keyboard only: every function in this cycle is reachable by keyboard — **not met**
  (cycle 001 review): typing, paste and scrollback are, but selection is mouse-only, so
  copy is not reachable from the keyboard. Keyboard selection mode is a cycle 2 item.
- [x] Contrast: default scheme text/background ratio ≥ 7:1
- [ ] Screen reader support (UI Automation / AT-SPI / NSAccessibility) — deferred to a later
  cycle; recorded as a known gap, not silently skipped
