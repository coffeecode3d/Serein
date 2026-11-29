//! Form factor for the mobile build.
//!
//! A phone gets one pane at a time and finger-sized controls; a desktop session
//! keeps today's layout untouched. The form factor comes from
//! `SEREIN_FORM_FACTOR` when the mobile launcher sets it, otherwise from the
//! window's shape.
//!
//! Nothing here talks to the compositor. Denial specifics (fullscreen, safe
//! areas, the shell keyboard) live in the desktop app and in
//! `packaging/arch-mobile`; this module only decides how much room a widget
//! needs and which screen is showing.

use egui::{Context, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set while a mobile layout is active.
///
/// Some widgets need it without a `&Context` in reach: the chat selection bands
/// in `select` ask this before letting a finger drag start a text selection.
static TOUCH_LAYOUT: AtomicBool = AtomicBool::new(false);

/// Whether the client is laid out for a finger right now.
pub(crate) fn touch_layout() -> bool {
	TOUCH_LAYOUT.load(Ordering::Relaxed)
}

/// Which kind of screen the client is drawing for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormFactor {
	#[default]
	Desktop,
	/// One pane at a time, drawer navigation, 44 px targets.
	Phone,
	/// Two panes where they fit, touch metrics, no drawer.
	Tablet,
}

impl FormFactor {
	pub fn is_mobile(self) -> bool {
		!matches!(self, Self::Desktop)
	}

	/// Reads the launcher's override. `auto` and an unset variable both fall
	/// through to [`Self::detect`].
	fn from_env() -> Option<Self> {
		match std::env::var("SEREIN_FORM_FACTOR").ok()?.as_str() {
			"phone" | "mobile" => Some(Self::Phone),
			"tablet" => Some(Self::Tablet),
			"desktop" => Some(Self::Desktop),
			_ => None,
		}
	}

	/// Window-shape fallback for source runs and `--demo` on the device.
	///
	/// Uses logical points, so a 1440p desktop monitor is never mistaken for a
	/// phone however its scale factor is reported. It also waits for a real
	/// touch: a touchscreen laptop keeps the desktop layout until a finger
	/// lands.
	fn detect(ctx: &Context, saw_touch: bool) -> Self {
		if !saw_touch {
			return Self::Desktop;
		}
		let size = ctx.content_rect().size();
		let (short, long) = if size.x <= size.y {
			(size.x, size.y)
		} else {
			(size.y, size.x)
		};
		if short <= 560.0 && long / short.max(1.0) >= 1.4 {
			Self::Phone
		} else if short <= 820.0 {
			Self::Tablet
		} else {
			Self::Desktop
		}
	}
}

/// Width a portrait phone should lay out at, in points.
const PHONE_PORTRAIT_POINTS: f32 = 411.0;
/// Width a landscape phone should lay out at, in points.
const PHONE_LANDSCAPE_POINTS: f32 = 900.0;
/// Fraction of the width a rightward drag may start in and still open the
/// drawer. The compositor owns the outermost strip for its own back gesture, so
/// the app's pull starts just inside it and runs to the middle of the screen,
/// which is where a thumb naturally swipes from.
const OPEN_BAND: f32 = 0.6;

/// Height of the composer strip above the keyboard, in points at zoom 1.
const COMPOSER_BAND: f32 = 120.0;
/// Smallest touch target that feels right with a thumb.
pub const TOUCH_TARGET: f32 = 44.0;

/// Mobile state that survives between frames.
pub struct Mobile {
	form: FormFactor,
	/// The form factor the touch metrics were last written for.
	styled: Option<FormFactor>,
	/// The client's own scale fix-up has run once.
	zoom_applied: bool,
	/// A touch event has been seen, so shape-based detection is trustworthy.
	saw_touch: bool,
	/// The navigation drawer is showing over the conversation.
	nav_open: bool,
	/// Channel the drawer was closed for, so selecting a channel closes it.
	nav_closed_for: Option<model::Id>,
	/// The focused text field was entered by tapping it, so the shell keyboard
	/// is up even if the compositor never reports its height.
	tapped_into_text: bool,
	/// Last value pushed to the compositor for the on-screen keyboard.
	ime_requested: bool,
	/// Status bar and gesture-band insets, in physical pixels as the shell
	/// reports them. Zero on a desktop, where the window manager insets the
	/// client for us.
	safe_top_px: f32,
	safe_bottom_px: f32,
	/// `SEREIN_DEBUG_NAV=1` holds the drawer open so its layout can be
	/// screenshotted without a thumb on the glass.
	debug_nav: bool,
	/// Last channel the drawer knew about, so the debug hook can reopen it.
	last_selection: Option<model::Id>,
	/// The channel list is folded away, leaving the server rail, like Discord's
	/// collapsed sidebar. Kept while the client runs and remembered per launch
	/// by the layout it lands in.
	sidebar_collapsed: bool,
}

/// Surface-logical pixels reserved at the top and bottom of the surface for the
/// shell's own chrome: `SEREIN_SAFE_TOP` / `SEREIN_SAFE_BOTTOM`.
///
/// Denial documents a 48 logical pixel status bar above ordinary app content,
/// so that is the default; a compositor that reserves nothing needs no change,
/// because the inset only applies to a surface covering its whole output.
fn inset_from_env(name: &str, default: f32) -> f32 {
	std::env::var(name)
		.ok()
		.and_then(|value| value.trim().parse::<f32>().ok())
		.filter(|value| value.is_finite() && *value >= 0.0)
		.unwrap_or(default)
}

impl Default for Mobile {
	fn default() -> Self {
		Self {
			form: FormFactor::Desktop,
			styled: None,
			zoom_applied: false,
			saw_touch: false,
			nav_open: false,
			nav_closed_for: None,
			safe_top_px: inset_from_env("SEREIN_SAFE_TOP", 48.0),
			safe_bottom_px: inset_from_env("SEREIN_SAFE_BOTTOM", 0.0),
			tapped_into_text: false,
			ime_requested: false,
			debug_nav: std::env::var("SEREIN_DEBUG_NAV").is_ok_and(|value| value != "0"),
			last_selection: None,
			sidebar_collapsed: false,
		}
	}
}

impl Mobile {
	pub fn form(&self) -> FormFactor {
		self.form
	}

	/// Refreshes the form factor, applies touch metrics when it changes and
	/// returns whether a mobile layout is active this frame.
	pub fn update(&mut self, ctx: &Context) -> bool {
		self.saw_touch |= ctx.input(|input| {
			input
				.events
				.iter()
				.any(|event| matches!(event, egui::Event::Touch { .. }))
		});
		let form =
			FormFactor::from_env().unwrap_or_else(|| FormFactor::detect(ctx, self.saw_touch));
		if form != self.form {
			self.form = form;
			if !form.is_mobile() {
				self.nav_open = false;
			}
		}
		if form.is_mobile() && self.styled != Some(form) {
			self.apply_touch_metrics(ctx);
			self.styled = Some(form);
		}
		if form.is_mobile() {
			self.apply_zoom(ctx);
		}
		// Everything touch-specific keys off this: the scroll areas' drag
		// scrolling, the message bands' pointer transparency, the selection
		// guards, the popup cap. It was never stored, so every one of those
		// fixes was dead code and a finger still selected text.
		TOUCH_LAYOUT.store(form.is_mobile(), Ordering::Relaxed);
		ctx.options_mut(|options| {
			options.touch_layout = form.is_mobile();
			if form.is_mobile() {
				// A slower desktop long-press is hard to hit with a thumb.
				options.input_options.max_click_duration = 0.45;
				options.input_options.max_click_dist = 12.0;
			}
		});
		form.is_mobile()
	}

	/// One-time fix-up for a compositor that reports a phone at desktop scale.
	///
	/// Denial hands the client physical pixels; if its output scale is 1 the
	/// whole interface would come out a third of the right size. Aim for a
	/// phone-width layout in points and let the existing zoom controls take over
	/// from there.
	fn apply_zoom(&mut self, ctx: &Context) {
		if self.zoom_applied {
			return;
		}
		let size = ctx.content_rect().size();
		if size.x < 1.0 || size.y < 1.0 {
			return;
		}
		let target = if size.x <= size.y {
			PHONE_PORTRAIT_POINTS
		} else {
			PHONE_LANDSCAPE_POINTS
		};
		// Points are physical pixels divided by the compositor's scale and by
		// egui's zoom, so the zoom that lands on `target` points is
		// (physical width) / (native scale * target).
		let points_per_pixel = ctx.pixels_per_point();
		let native_scale = ctx
			.input(|input| input.viewport().native_pixels_per_point)
			.filter(|scale| *scale > 0.0)
			.unwrap_or(points_per_pixel);
		let physical_width = size.x * points_per_pixel;
		let zoom = physical_width / (native_scale * target);
		// Only correct a wrong scale. A compositor that already reports sane
		// points leaves the user's zoom preference alone.
		if zoom.is_finite() && (0.5..=4.0).contains(&zoom) && (zoom - 1.0).abs() > 0.05 {
			ctx.set_zoom_factor(zoom);
		}
		self.zoom_applied = true;
	}

	/// Finger-sized spacing. Rewritten when a theme change reinstalls the style.
	fn apply_touch_metrics(&self, ctx: &Context) {
		ctx.all_styles_mut(|style| {
			style.spacing.item_spacing = Vec2::new(10.0, 10.0);
			style.spacing.button_padding = Vec2::new(12.0, 10.0);
			style.spacing.interact_size = Vec2::new(TOUCH_TARGET, TOUCH_TARGET);
			style.spacing.icon_width = 20.0;
			style.spacing.menu_margin = egui::Margin::same(6);
			style.spacing.scroll.bar_width = 8.0;
			style.spacing.scroll.bar_inner_margin = 6.0;
			// A still finger is a long-press, not a hover: hold tooltips back.
			style.interaction.tooltip_delay = 0.9;
			// Long-press opens message actions, so it has to be easy to hit: a
			// shorter hold than a desktop "press and hold for a menu".
			style.interaction.show_tooltips_only_when_still = true;
			style.interaction.show_tooltips_only_when_still = true;
			// Dragging across a label would otherwise start a text selection and
			// swallow the swipe, so scrolling stopped working on touch.
			style.interaction.selectable_labels = false;
		});
	}

	/// Re-applies touch metrics if a theme switch dropped them. Cheap to call.
	pub fn ensure_metrics(&mut self, ctx: &Context) {
		if !self.form.is_mobile() {
			return;
		}
		let touch_sized = ctx.global_style().spacing.interact_size.y >= TOUCH_TARGET - 0.5;
		if !touch_sized {
			self.apply_touch_metrics(ctx);
		}
	}

	/// Keyboard height to reserve when the shell never reports one.
	///
	/// The composer is only lifted while a field was tapped into, so this never
	/// floats above a keyboard that is not there.
	pub fn fallback_keyboard_height(&self, ctx: &Context) -> f32 {
		if !self.form.is_mobile() || !self.tapped_into_text {
			return 0.0;
		}
		let ratio = std::env::var("SEREIN_KEYBOARD_FALLBACK")
			.ok()
			.and_then(|value| value.trim().parse::<f32>().ok())
			.filter(|value| (0.1..=0.8).contains(value))
			.unwrap_or(0.36);
		ctx.content_rect().height() * ratio
	}

	/// Ask for, or release, the shell's keyboard on a focus change.
	///
	/// egui only nudges the compositor when its own idea of the text input
	/// changes, which on Wayland occasionally means the keyboard never appears
	/// although the field has focus. Saying it explicitly is one call per change.
	pub fn sync_ime(&mut self, ctx: &Context, wanted: bool) {
		if !self.form.is_mobile() && !wanted {
			return;
		}
		if self.ime_requested == wanted {
			return;
		}
		self.ime_requested = wanted;
		ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(wanted));
	}

	pub fn nav_open(&self) -> bool {
		self.nav_open
	}

	/// Opens the drawer, remembering which channel it was opened on so merely
	/// redrawing that channel does not slam it shut again.
	pub fn open_nav(&mut self, selected: Option<model::Id>) {
		self.nav_open = true;
		self.nav_closed_for = selected;
	}

	pub fn close_nav(&mut self) {
		self.nav_open = false;
	}

	pub fn sidebar_collapsed(&self) -> bool {
		self.sidebar_collapsed
	}

	pub fn toggle_sidebar(&mut self) {
		self.sidebar_collapsed = !self.sidebar_collapsed;
	}

	/// Wide enough to keep the navigation beside the conversation instead of
	/// hiding it behind a drawer: a phone in landscape, or a tablet.
	pub fn inline_navigation(&self, ctx: &Context) -> bool {
		self.form.is_mobile() && ctx.content_rect().width() >= 720.0
	}

	/// Picking a *different* channel is the phone's "go forward": the drawer
	/// gets out of the way. Opening it on the current channel must not.
	pub fn track_selection(&mut self, selected: Option<model::Id>) {
		self.last_selection = selected;
		if self.debug_nav {
			self.nav_open = true;
			self.nav_closed_for = selected;
			return;
		}
		if selected != self.nav_closed_for {
			self.nav_closed_for = selected;
			self.nav_open = false;
		}
	}

	/// Space the shell's own chrome needs, in points at the current zoom.
	///
	/// Zero when the shell already laid the window out inside its bars: Denial
	/// reserves the status bar for ordinary toplevels and only the fullscreen
	/// (monitor-sized) case needs the client to do it.
	pub fn insets(&self, ctx: &Context) -> (f32, f32) {
		if !self.form.is_mobile() {
			return (0.0, 0.0);
		}
		let height = ctx.content_rect().height();
		let covers_output = ctx.input(|input| {
			input
				.viewport()
				.monitor_size
				.is_some_and(|monitor| height >= monitor.y - 2.0)
		});
		if !covers_output {
			return (0.0, 0.0);
		}
		// Logical pixels to egui points is a division by the zoom factor, since
		// zoom multiplies pixels per point.
		let zoom = ctx.zoom_factor().max(0.1);
		(self.safe_top_px / zoom, self.safe_bottom_px / zoom)
	}

	/// A finger landing outside the field being edited closes the shell
	/// keyboard. Without this the compositor re-shows its keyboard on every
	/// later tap, because the text input was never released.
	pub fn drop_text_input_outside_focus(&mut self, ctx: &Context) {
		if !self.form.is_mobile() {
			return;
		}
		if !ctx.input(|input| input.pointer.any_pressed()) {
			return;
		}
		let Some(pos) = ctx.input(|input| input.pointer.press_origin()) else {
			return;
		};
		let Some(focused) = ctx.memory(|memory| memory.focused()) else {
			return;
		};
		// The focused widget is the text area, but the composer's buttons and
		// padding sit around it: tapping those must not drop the keyboard, or it
		// reopens and closes as the thumb wanders across the row.
		let bottom_strip = egui::Rect::from_min_max(
			egui::pos2(0.0, ctx.content_rect().bottom() - COMPOSER_BAND),
			ctx.content_rect().right_bottom(),
		);
		let inside = ctx
			.read_response(focused)
			.is_some_and(|response| response.rect.expand(20.0).contains(pos))
			|| bottom_strip.contains(pos);
		self.tapped_into_text = inside;
		if !inside {
			ctx.memory_mut(|memory| memory.stop_text_input());
		}
	}

	/// Drawer swipes that stay clear of the compositor's edge bands.
	///
	/// Denial owns the screen edges and cancels the client's touch sequence
	/// once it recognises one of its own gestures, so back is the compositor's
	/// Escape (see `ui::show`), not a swipe we could ever see.
	pub fn gestures(&mut self, ctx: &Context, selected: Option<model::Id>) {
		if !self.form.is_mobile() {
			return;
		}
		let width = ctx.content_rect().width();
		let (press, pos, dragging) = ctx.input(|input| {
			(
				input.pointer.press_origin(),
				input.pointer.interact_pos(),
				input.pointer.is_decidedly_dragging(),
			)
		});
		let (Some(press), Some(pos)) = (press, pos) else {
			return;
		};
		if !dragging {
			return;
		}
		let dx = pos.x - press.x;
		if self.nav_open {
			// Any leftward drag closes it; the drawer covers most of the screen,
			// so the usual "swipe the thing out the way you brought it in" works.
			if dx < -width * 0.16 {
				self.nav_open = false;
			}
			return;
		}
		// From the left third, so the pull works even though the compositor owns
		// the outermost pixels for its own back gesture.
		if press.x > width * OPEN_BAND || dx <= width * 0.16 {
			return;
		}
		self.open_nav(selected);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The touch flag is process-wide, so tests that drive it must take turns.
	pub(super) static TOUCH_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

	fn touch() -> egui::Event {
		egui::Event::Touch {
			device_id: egui::TouchDeviceId(0),
			id: egui::TouchId(0),
			phase: egui::TouchPhase::Start,
			pos: egui::pos2(200.0, 400.0),
			force: None,
		}
	}

	fn frame(ctx: &egui::Context, size: egui::Vec2, events: Vec<egui::Event>) -> bool {
		let _guard = TOUCH_LOCK.lock().unwrap_or_else(|error| error.into_inner());
		let mut mobile = Mobile::default();
		let mut form = false;
		// Touch state is sticky across frames, so both frames run on one instance.
		let _ = mobile.update(ctx);
		for events in [Vec::new(), events] {
			let input = egui::RawInput {
				screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
				events,
				focused: true,
				time: Some(0.0),
				..Default::default()
			};
			ctx.run_ui(input, |ui| {
				form = mobile.update(ui.ctx());
			})
			.drop_without_applying_deltas();
		}
		form
	}

	#[test]
	fn phone_layout_needs_a_touch_first() {
		let ctx = egui::Context::default();
		// No finger has landed, so a small window still gets the desktop layout.
		assert!(!frame(&ctx, egui::vec2(411.0, 891.0), Vec::new()));
	}

	#[test]
	fn a_touched_phone_is_recognised_but_a_laptop_is_not() {
		let ctx = egui::Context::default();
		assert!(frame(&ctx, egui::vec2(411.0, 891.0), vec![touch()]));
		let ctx = egui::Context::default();
		// A 1080p touchscreen laptop keeps the desktop layout.
		assert!(!frame(&ctx, egui::vec2(1600.0, 1000.0), vec![touch()]));
	}

	#[test]
	fn picking_a_channel_closes_the_drawer_and_reopening_keeps_it() {
		let mut mobile = Mobile::default();
		// Opening the drawer on channel 1 leaves it open while channel 1 redraws.
		mobile.open_nav(Some(model::Id(1)));
		mobile.track_selection(Some(model::Id(1)));
		assert!(mobile.nav_open());
		// Moving to channel 2 is "go forward".
		mobile.track_selection(Some(model::Id(2)));
		assert!(!mobile.nav_open());
		// Reopening on channel 2 keeps it open, and a redraw does not close it.
		mobile.open_nav(Some(model::Id(2)));
		mobile.track_selection(Some(model::Id(2)));
		assert!(mobile.nav_open());
	}

	#[test]
	fn a_panel_fits_inside_the_drawer_area() {
		// The drawer draws the navigation column's `Panel` inside an `Area`. If
		// that stops being legal in a future egui, this fails loudly instead of
		// leaving a blank drawer on the phone.
		let ctx = egui::Context::default();
		let size = egui::vec2(411.0, 891.0);
		for _ in 0..2 {
			let input = egui::RawInput {
				screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
				focused: true,
				..Default::default()
			};
			ctx.run_ui(input, |ui| {
				egui::Area::new(egui::Id::unique("drawer"))
					.fixed_pos(egui::Pos2::ZERO)
					.show(ui.ctx(), |ui| {
						ui.set_min_size(size);
						ui.set_max_size(size);
						egui::Panel::left("drawer-column")
							.exact_size(380.0)
							.show(ui, |ui| {
								ui.label("channels");
							});
					});
			})
			.drop_without_applying_deltas();
		}
	}
}

#[cfg(test)]
mod touch_state_tests {
	use super::*;

	fn run(ctx: &Context, mobile: &mut Mobile, size: egui::Vec2, events: Vec<egui::Event>) -> bool {
		let mut result = false;
		ctx.run_ui(
			egui::RawInput {
				screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
				events,
				focused: true,
				..Default::default()
			},
			|ui| {
				result = mobile.update(ui.ctx());
			},
		)
		.drop_without_applying_deltas();
		result
	}

	#[test]
	fn a_phone_frame_sets_the_global_and_a_desktop_frame_clears_it() {
		// Everything touch-specific reads this flag, and it once went several
		// builds never being stored, which silently disabled all of it.
		let touch = egui::Event::Touch {
			device_id: egui::TouchDeviceId(7),
			id: egui::TouchId(0),
			phase: egui::TouchPhase::Start,
			pos: egui::pos2(200.0, 400.0),
			force: None,
		};
		let _guard = super::tests::TOUCH_LOCK
			.lock()
			.unwrap_or_else(|error| error.into_inner());
		TOUCH_LAYOUT.store(false, Ordering::Relaxed);
		let ctx = Context::default();
		let mut mobile = Mobile::default();
		assert!(run(
			&ctx,
			&mut mobile,
			egui::vec2(411.0, 891.0),
			vec![touch]
		));
		assert!(touch_layout(), "a phone frame must set the touch flag");
		assert!(ctx.options(|options| options.touch_layout));

		let ctx = Context::default();
		let mut desktop = Mobile::default();
		assert!(!run(
			&ctx,
			&mut desktop,
			egui::vec2(1600.0, 1000.0),
			Vec::new()
		));
		assert!(!touch_layout(), "a desktop frame must clear it");
		assert!(!ctx.options(|options| options.touch_layout));
	}
}
