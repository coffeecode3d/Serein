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
/// Points from the left edge where a drag counts as "open the drawer".
const EDGE_BAND: f32 = 24.0;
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
			style.interaction.show_tooltips_only_when_still = true;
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

	pub fn nav_open(&self) -> bool {
		self.nav_open
	}

	pub fn open_nav(&mut self) {
		self.nav_open = true;
	}

	pub fn close_nav(&mut self) {
		self.nav_open = false;
	}

	/// Picking a channel is the phone's "go forward": the drawer gets out of
	/// the way. Also closes it after a back/forward history jump.
	pub fn track_selection(&mut self, selected: Option<model::Id>) {
		if !self.nav_open {
			self.nav_closed_for = selected;
			return;
		}
		if selected != self.nav_closed_for {
			self.nav_open = false;
		}
		self.nav_closed_for = selected;
	}

	/// Edge swipes for the drawer, matching the gesture language of every
	/// phone shell: pull in from the left edge, push out to the right.
	///
	/// Thresholds are fractions of the surface so they feel the same at any
	/// zoom. Vertical scrolling is untouched; a drag that never leaves the left
	/// edge band simply does nothing until it commits.
	pub fn gestures(&mut self, ctx: &Context) {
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
			if dx < -width * 0.22 {
				self.nav_open = false;
			}
		} else if press.x <= EDGE_BAND && dx > width * 0.18 {
			self.nav_open = true;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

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
		mobile.open_nav();
		// The drawer opened for channel 1; moving to channel 2 is "go forward".
		mobile.track_selection(Some(model::Id(1)));
		mobile.open_nav();
		mobile.track_selection(Some(model::Id(2)));
		assert!(!mobile.nav_open());
		mobile.open_nav();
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
