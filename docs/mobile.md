# Serein on Linux mobile (Denial + pixel 7 pro)

This document is the working plan for the mobile port that lives in this fork.
It covers the reference device (Pixel 7 Pro on Omarchy Mobile / omamobile), the
Denial compositor and mobile shell, and the concrete UI work needed to make the
desktop client usable with fingers on a 1440×3120 panel.

Upstream Serein targets Windows, macOS and x86-64 Linux. Nothing here is meant
to regress those targets: every mobile change is gated on a form factor that a
desktop session never selects.

## Reference target

| Item | Value |
|---|---|
| Device | Pixel 7 Pro (`cheetah`), Tensor G2, 12 GiB |
| GPU | Mali-G710 MC7, `panthor` kernel driver, Mesa 26.2.4 (`omamobile`) |
| Compositor | Denial `deniald` (Flutter + Impeller/Vulkan), mobile shell profile |
| Display | DSI-1, 1440×3120 @ 120 Hz |
| Session env | `DENIAL_SHELL_PROFILE=mobile`, `DENIAL_RENDER_DEVICE=/dev/dri/renderD128` |
| Distro | Arch Linux ARM (Omarchy packages), systemd, SDDM autologin |
| Tools | rustup (toolchain pinned to 1.99.1 by `rust-toolchain.toml`) |

## Why a native build instead of Flatpak

The Flatpak story on this device is already known to be broken at the graphics
layer: runtimes ship their own Mesa, which does not recognise the Mali-G710 /
panthor pairing, so Vulkan falls back to lavapipe and GL fails to create a dri2
screen. Everything then rasterises on the CPU (see `flatpak-gpu-mali-fix.md` in
the parent directory). A wgpu client is exactly the kind of app that would end
up on lavapipe.

So the mobile build is a native `pacman` package:

- `packaging/arch-mobile/PKGBUILD` — `serein-mobile-git`, aarch64 native build
- `packaging/arch-mobile/serein-mobile.sh` — wrapper that sets sane mobile defaults
- `packaging/arch-mobile/serein.desktop` — app id stays `cz.viceverse.serein`

The app id matters: Denial keys its window handling, and any future portal work,
off `cz.viceverse.serein`. Keep it identical to the desktop package so nothing
has to special-case the phone.

## Milestone 0 — it runs at all

Success here is: `serein --demo` draws the synthetic conversations at a sane
size, at a usable frame rate, and does not eat the battery.

1. **Build.** On device:

   ```sh
   sudo pacman -S --needed base-devel cmake clang libclang git pkgconf \
       gtk4 webkitgtk-6.0 alsa-lib libxkbcommon vulkan-icd-loader \
       fontconfig
   rustup toolchain install 1.99.1 --profile minimal
   CARGO_BUILD_JOBS=4 cargo build --release --locked -p serein
   ```

   BoringSSL builds from source (`CMake` + `libclang`), and `deepfilternet` is a
   large Rust crate; expect a long first build on a phone. Use 4 jobs and make
   sure zram/swap is on. Voice pulls in `libasound`, so `alsa-lib` is required
   even if you never join a call.

2. **Renderer.** Linux wgpu defaults to Vulkan. On this device Vulkan means
   PanVK, which is what Denial itself uses successfully. If the surface comes
   up black or the adapter is a software rasteriser, try, in order:

   ```sh
   WGPU_BACKEND=vulkan serein --demo     # PanVK
   WGPU_BACKEND=gl serein --demo         # EGL on panfrost_dri.so
   ```

   The chosen adapter is printed on stderr. Settings → General → Graphics also
   exposes the API picker, and the choice is stored per device.

3. **Scale.** Denial reports the output at 1440×3120. If it reports scale 1,
   egui will lay out at native pixels and everything will be a third of the
   size it should be. The mobile mode sets `pixels_per_point` from a sane
   default for the panel (≈3.2–3.6) and keeps the existing zoom controls
   working, so a wrong guess is one pinch (or Settings → Appearance → zoom)
   away from correct.

4. **Window.** Mobile mode asks for a borderless, fullscreen viewport. Denial's
   mobile shell draws no decorations anyway; asking for neither decorations nor
   a title strip keeps the app out of the compositor's gesture corners.

5. **Keyboard.** egui-winit already translates winit's IME events, and winit's
   Wayland backend speaks `zwp_text_input_v3`, which Denial's built-in keyboard
   drives. Verify with the demo composer: tapping the text box must raise the
   shell keyboard, typing must land in the composer, and the view must not
   scroll under the keyboard (see milestone 2).

## Milestone 1 — shell integration

- **Autostart / launcher.** Install the desktop file; Denial's mobile home grid
  picks it up. `Exec=serein-mobile` runs the wrapper.
- **Fullscreen.** Mobile mode requests fullscreen at startup. Rotate to
  landscape and back; the layout must reflow, not letterbox.
- **Safe areas.** Denial's status bar and gesture edges overlap the surface if
  the app paints into them. Mobile mode reserves a top inset for the status
  bar and keeps interactive rows out of the bottom 24 logical pixels (the
  two-finger-to-minimize gesture lives in the bottom 48 px of a window).
- **Notifications.** Serein's own toasts are in-app. Native notifications on
  Linux come through `org.freedesktop.Notifications`; Denial's mobile shell
  shows notification history, so wiring `notifications.rs` to a real DBus call
  is worth doing before the app is used for real messages.
- **Credential storage.** There is no Secret Service on a bare Denial session
  unless `gnome-keyring` (or `keepassxc`'s fdo provider) is running. Either
  install and unlock one at login, or use Settings → Storage → plaintext
  fallback. This is a deliberate, visible choice; do not silently change it.
- **Login.** Sign-in opens a separate GTK4/WebKitGTK window. On a phone that
  window must be sized to the work area, must request text input correctly for
  the shell keyboard, and must be closable without a title bar. This is the
  most likely place to need Denial-specific handling.

## Milestone 2 — the actual mobile layout

The desktop UI is one navigation column (server rail + channel list + account
card), a conversation pane and an optional member list, all in `ui::show`.
On a phone only one of those can be on screen, so mobile mode is a navigation
*stack*, not a squeezed desktop:

| Desktop | Mobile |
|---|---|
| rail + channel list always visible | one screen at a time: guild list → channel list → conversation |
| members panel | sheet over the conversation, dismissed by swipe down |
| title bar with window controls | none; a back affordance in the conversation header |
| hover tooltips, right-click menus | long-press (egui already maps a still long touch to a secondary click) |
| 36–38 px controls | 44–48 px targets, 8–12 px gaps |
| composer with attachments tray | composer grows, keyboard inset applied, send button thumb-reachable |
| inline search pane | full-screen search screen |
| settings as a centred dialog | full-screen pages with a back button |

Implementation order:

1. `ui::mobile` decides the form factor (env override, then window shape) and
   applies touch metrics once per frame. **Done**: `crates/ui/src/mobile.rs`.
2. `show` branches: when mobile, the navigation column moves into a drawer over
   the conversation, opened by the header button or a left-edge drag and closed
   by tapping the backdrop, swiping left, or picking a channel. **Done**:
   `MessagingUi::navigation`, `MessagingUi::mobile_drawer`,
   `MessagingUi::mobile_menu_button`.
3. The window itself: fullscreen, no decorations, no 600-point minimum, and the
   login webview maximised. **Done**: `apps/desktop/src/main.rs`,
   `crates/platform/src/login_linux.rs`.
4. Replace right-click-only affordances with a visible "⋮" where the menu is
   important on a phone (message actions, channel menu, member actions).
   **Not yet.**
5. Audit every fixed pixel width: `notifications::RAIL_WIDTH`, sidebar minimum
   widths, dialog widths, the member list's columns, image viewer close buttons,
   the emoji picker grid. **Not yet**; the narrow member list already falls back
   to a dialog (`members_narrow_open`), which is the right shape on a phone.
6. Settings and search as full-screen pages instead of centred dialogs.
   **Search is full-screen on phones now**; settings are still dialogs.

## What the first slice does

- `SEREIN_FORM_FACTOR=phone|tablet|desktop` (the launcher sets `phone`).
  Without it, a genuine touch event on a small window enables mobile mode, so a
  touchscreen laptop stays desktop until a finger lands, and a mouse-driven
  desktop never changes at all.
- Touch metrics: 44 pt minimum targets, 10 pt gaps, wider scrollbars, tooltips
  held back until a still long-press, since a finger resting on a row is not a
  hover.
- A one-time zoom fix so a compositor reporting 1:1 pixels still lays out at
  phone width (~411 pt portrait, ~900 pt landscape). Manual zoom still wins
  afterwards.
- Drawer navigation with a hand-drawn menu button (the icon set has no menu
  glyph), dimmed backdrop, tap-outside to close, left-edge pull-in and
  leftward swipe to dismiss.
- `cargo test -p ui --lib mobile::` covers detection and drawer bookkeeping. Do not set
  `SEREIN_FORM_FACTOR=phone` for it: the override wins over detection, and the tests
  that expect a desktop frame to stay desktop then fail by design.

Known gap after slice one: the conversation is still a desktop conversation at
phone width. It works, and it is the right thing to look at on the device
before rewriting anything, but the composer, member list and settings still
assume a pointer and a wide window.

## Testing without a Discord account

```sh
SEREIN_FORM_FACTOR=phone serein --demo
```

`--demo` runs synthetic conversations and never touches the network, which is
the fastest way to check scale, touch targets, scrolling, long-press context
menus and the keyboard on the device. It also means a layout regression cannot
cost you a live session.

## Denial-specific notes

- The app id stays `cz.viceverse.serein`. Denial's mobile shell launches it from
  the home grid as an ordinary Wayland app.
- Fullscreen is requested at startup. Denial's own gestures still win at the
  edges: one finger from a corner moves the window, two fingers down in the
  bottom 48 px minimises, four fingers pinched inward closes. The app must not
  put anything important in those bands.
- The on-screen keyboard is the compositor's. If it resizes the surface, egui
  reflows and the composer stays put. If Denial ever overlays it instead, the
  composer needs a bottom inset equal to the keyboard height; watch for that on
  the device.
- Rotation is driven by Phonewave's `steinerd`; the app only sees a resized
  surface. The drawer width and zoom are recomputed from the new shape, so a
  rotation does not leave a 411-point column stranded in landscape.
- No Secret Service means no keyring: see milestone 1.

## Milestone 3 — performance and power

- The UI redraws on change already; a phone should not be asked for 120 Hz
  steady rendering. Leave Steady refresh off, and cap the egui repaint cadence
  while the keyboard animation runs.
- Image and video decoding is the expensive part on a Tensor G2: keep the
  existing bounded caches, and consider forcing the resized proxy for
  attachments over ~2 MP.
- Watch thermal throttling with long voice calls; the voice engine's AEC and
  the video decoders are the hot paths, not egui.

## What is verified where

| Area | Status |
|---|---|
| Desktop build (x86-64 host) | `cargo check -p ui` and the ui test suite pass; desktop layout unchanged without the env var |
| aarch64 native build | untested until the PKGBUILD is run on device |
| PanVK rendering | Denial proves the stack works; Serein's wgpu path untested |
| Touch input | unit-tested detection and drawer bookkeeping; untested on Denial |
| Shell keyboard | winit text-input-v3 → Denial keyboard; untested |
| Login webview on mobile | webview now maximised; untested on device, highest-risk item |
| Long-running call on battery | untested |
