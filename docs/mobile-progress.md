# Mobile port — working notes

State of the fork, what is proven on the device, and what is still open. Read this
before touching the mobile code; several bugs here were caused by a fix that
silently did nothing.

## Where things live

| Thing | Path |
| --- | --- |
| Form factor, touch flag, insets, gestures | `crates/ui/src/mobile.rs` |
| Window setup, keyboard inset, launcher | `apps/desktop/src/main.rs` |
| Denial keyboard-inset protocol binding (the only `unsafe`) | `crates/denial-insets/` |
| Packaging, launcher wrapper, demo entry | `packaging/arch-mobile/` |
| Vendored egui local changes | `vendor/egui/SEREIN-PATCH.md` |
| This file | `docs/mobile-progress.md` |

## Build loop on the device

The phone builds natively. Never use the upstream release profile there: it is
`lto = "fat"` with `codegen-units = 1`, which needs ~8.5 GB for one rustc and
will thrash an 11 GB phone into an unresponsive state.

```sh
systemd-run --unit=serein-build --collect \
  -p MemoryMax=8G -p MemoryHigh=6G -p CPUQuota=600% \
  --uid=coffeecode --setenv=HOME=/home/coffeecode \
  --setenv=CARGO_BUILD_JOBS=6 \
  --setenv=CARGO_PROFILE_RELEASE_LTO=thin \
  --setenv=CARGO_PROFILE_RELEASE_DEBUG=0 \
  --setenv=CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
  --working-directory=/home/coffeecode/serein-mobile \
  /usr/bin/cargo build --release --locked -p serein --features demo
```

~12 minutes at six jobs. `~/serein-mobile/target/release/serein`, symlinked to
`/usr/local/bin/serein`; launch via the `Serein (demo)` entry so the window goes
to the phone rather than the desk.

## Denial facts, read from the compositor source

- `compositor/protocol/denial-insets-v1.xml`, `docs/MOBILE_APP_INSETS.md`.
- `denial_insets_manager_v1` v2: `set_self_managed`, `get_keyboard_inset`.
- `denial_keyboard_inset_v1.inset(height, duration)`: height in **surface-logical**
  pixels; egui points = height / zoom factor, because zoom multiplies pixels per point.
- `keyboard_inset_height()` returns 0 unless `mobile_shell && surface_on_phone()`.
- Creating the inset object stops the shell lifting the window.
- Status bar is 48 logical pixels.
- Seat advertises pointer+keyboard+touch (`capabilities(7)`), so touches do arrive.
- `insets.rs` sets `keyboard_insets.height` only from `set_keyboard_height`, which
  one wire command (`PanelMotion`) calls. If the shell only sends panel motion while
  dragging the keyboard, show/hide never change the reported height.

## Verified working on the device

- Renders on Mali-G710 through PanVK (`WGPU_BACKEND` default).
- Drawer: opens from the header button and by pulling from the left 60%; slides
  over 260 ms; closed by backdrop tap, leftward swipe, picking a channel, Escape.
- Inline navigation in landscape (rail + channel list beside the chat).
- Collapsible sidebar: chevron folds the channel list away leaving the rail.
- Chat scrolls by finger, including starting on text.
- Channel list scrolls by finger.
- Composer lift follows the shell's keyboard via the fallback (see below).

## Things that bit me (do not repeat)

- `TOUCH_LAYOUT.store` was edited into `mobile.rs` by a patch that silently did not
  match. For five builds `touch_layout()` returned `false`, so every touch fix was
  dead code. There is now a unit test asserting a phone frame sets it.
- `egui::Options::touch_layout` is the only flag; `has_touch_screen()` is not
  trustworthy because a compositor may deliver a finger as a pointer.
- Creating `denial_keyboard_inset_v1` makes the shell stop lifting the window, so it
  is a trade: report-for-lift.
- `ViewportCommand::IMEAllowed` fights `egui-winit`, which keeps its own `allow_ime`
  and reapplies `false` next pass. Never send it.
- egui hands a press to the topmost widget that senses it. A `Sense::DRAG` band
  therefore blocks the scroll area underneath; `Sense::CLICK` does not and still
  supports long press (delivered as a secondary click).
- Denial's edge gestures own the outermost strip: an app pull must start inside it.

## Fixed and confirmed on the device

Keyboard raises on tap and drops when dismissed (tap outside the composer strip
releases the field; a tap inside a focused field re-requests the panel, which is
what denial-text-input-panel-v1 documents). Composer lifts by focus, so it rises
as a conversation opens. Chat, channel list and server rail all scroll by finger. The rail is the only
widget that bypasses egui's scroll handling: it is mostly click-sensing tiles, and
egui only starts a background drag where nothing claimed the press, so a finger
had to land in a gap between servers. On touch the rail's drag source is off and
the pointer moves it directly, anywhere on the panel. Long press
on any part of a message opens its actions (distance-from-origin hold, 350 ms).
Drawer pulls from the left 60%, slides over 260 ms. Rail name cards and the
message toolstrip never appear on touch. Menus: 34 pt rows, capped to the screen
with their own scrolling.

## Known Denial-side gaps

- `keyboard_inset_height()` returns 0 unless `mobile_shell && surface_on_phone()`,
  and the height is only assigned from `PanelMotion`. A client therefore cannot
  rely on the reported height; the composer reserves 36% of the window instead
  (`SEREIN_KEYBOARD_FALLBACK`).
- The status bar is painted over a fullscreen surface; 48 logical pixels are
  reserved by default (`SEREIN_SAFE_TOP`).

## Open

1. Keyboard does not push the composer at chat open; the fallback triggers only on a
   tap. Fix: drive it from `memory.focused()` rather than a tap flag.
2. Second tap on the composer makes the keyboard bounce. Prime suspect: the 450 ms
   `max_click_duration` turns a normal tap into a long touch (secondary click), which
   blurs the field. Raise it for touch.
3. Message hover toolbar must not appear on touch; a long press should open the full
   actions menu instead. Gate lives in `timeline.rs` around the `toolbar_rect` block.
4. Server rail scrolling works about one attempt in ten: the rail goes through
   `scroll::Session::attach`, a custom scroller that handles the pointer itself.
   Bypass it on touch the way the channel list does.
5. Context menus: popup cap exists in the vendored egui; row density is 38 pt.
