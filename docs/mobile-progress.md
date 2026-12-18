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

## Upstream merge (December 2026)

The fork was merged with upstream `main` at `fb2faa47` (207 upstream commits). Conflicts were in
the three files both sides rewrote heavily: `crates/ui/src/lib.rs` (upstream split `show` into
`show` and `show_frame`, and inlined the navigation column), `notifications.rs` (rail content
gained the live-edge read skip) and `timeline.rs` (row menu conditions). The mobile layout keeps
upstream's inline column for landscape/tablet and the drawer for portrait, and the rail keeps one
scroll path (below). Upstream also removed `workspace.package.rust-version`, so
`denial-insets` no longer inherits it.

After the merge the toolchain is 1.100.1 (`rust-toolchain.toml`) and the UI crate builds and its
tests pass with `cargo test -p ui --lib`.

## Touch polish after the merge

- **Long press reaches every menu.** egui's press-and-hold only runs when it saw real touch
  events; Denial can deliver a finger as a pointer, so context menus never opened. The vendored
  egui now treats a still primary press as the long touch when `Options::touch_layout` is set,
  and schedules the repaint at the threshold. `mobile::long_press` is the app-level version for
  rows whose press lands on a child widget (message rows, result cards).
- **Menus stay above the keyboard.** The app reports the animated keyboard height as egui's
  new `Options::bottom_inset`; popup placement and the menu height cap keep floating UI out
  of that strip instead of opening it under the keys.
- **Rail scrolling has one path again.** A finger drag that starts on a click-sensing tile does
  reach a plain `ScrollArea` (covered by a test in `scroll.rs`), so the hand-rolled pointer drag
  is gone: the rail uses egui's drag with its kinetic fling, plus Serein's session for the wheel.
  Server tiles stop sensing drag on touch (folder rows already did), so a swipe over an icon
  scrolls instead of starting a reorder; reordering stays a desktop affordance.
- **Search on a phone is a full screen.** While search is open in portrait, the header row is a
  back arrow plus the full-width query field, and the results take the whole body instead of a
  60% column beside the chat. Landscape and tablets keep the side pane.
- **Search results are thumb-sized.** The toolbar wraps instead of clipping, chips are at least
  40 points tall, the pager buttons grow to 40 points, the filter popup caps to the screen and
   scrolls, and each result card has a visible "more" button for its menu.

## Known Denial-side gaps

- `keyboard_inset_height()` returns 0 unless `mobile_shell && surface_on_phone()`,
  and the height is only assigned from `PanelMotion`. A client therefore cannot
  rely on the reported height; the composer reserves 36% of the window instead
  (`SEREIN_KEYBOARD_FALLBACK`).
- The status bar is painted over a fullscreen surface; 48 logical pixels are
  reserved by default (`SEREIN_SAFE_TOP`).

## Open

1. Composer lift at chat open still needs a device check: the fallback now follows
   `memory.focused()` instead of a tap flag, but Denial's reported inset stays unreliable.
2. Second tap on the composer making the keyboard bounce: `max_click_duration` is 850 ms for
   touch now, which is the suspected fix; confirm on the phone.
3. Menu density on touch (34-point rows, 72% width cap) and the popup scroll need eyes on the
   device.
4. Settings are still centered dialogs on a phone, not full-screen pages.
5. Channel and voice rows no longer sense drag on touch, so scrolling always wins; drag
   reordering is desktop-only until a long-press reorder (or a menu action) is added.
