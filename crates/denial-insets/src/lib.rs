//! Denial's keyboard inset protocol (`denial_insets_manager_v1` v2).
//!
//! Denial's mobile shell does not resize an application to keep it clear of the
//! on-screen keyboard: a surface it presents full-screen keeps its size and the
//! keyboard covers it. The shell offers `denial_keyboard_inset_v1` for clients
//! that lay their own content out, reporting the covered height and the motion
//! duration.
//!
//! winit owns the Wayland connection, so this binds the manager on winit's own
//! `wl_display` and creates the inset object for winit's `wl_surface`, using the
//! raw handles `eframe` exposes. The proxies land on winit's default queue, so
//! its normal dispatch loop delivers the event; we never dispatch ourselves and
//! never add a roundtrip that could re-enter winit.
//!
//! Everything here is optional: a compositor without the global simply leaves
//! the height at zero and the client behaves as before.

#![allow(non_camel_case_types, non_snake_case)]

use std::os::raw::{c_char, c_int, c_void};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
pub struct wl_interface {
	name: *const c_char,
	version: c_int,
	method_count: c_int,
	methods: *const wl_message,
	event_count: c_int,
	events: *const wl_message,
}

#[repr(C)]
pub struct wl_message {
	name: *const c_char,
	signature: *const c_char,
	types: *const *const wl_interface,
}

// libwayland keeps these tables alive for the lifetime of the proxies, and the
// protocol definitions are immutable, so sharing them across threads is sound.
unsafe impl Send for wl_interface {}
unsafe impl Sync for wl_interface {}
unsafe impl Send for wl_message {}
unsafe impl Sync for wl_message {}

#[repr(C)]
struct wl_registry_listener {
	global: extern "C" fn(*mut c_void, *mut c_void, u32, *const c_char, u32),
	global_remove: extern "C" fn(*mut c_void, *mut c_void, u32),
}

#[repr(C)]
struct inset_listener {
	// Wayland event callbacks are (data, object, ...args). Dropping the object
	// shifts every argument by one pointer, which is how a pointer's low half
	// arrived here as a keyboard height.
	inset: extern "C" fn(*mut c_void, *mut c_void, u32, u32),
}

#[link(name = "wayland-client")]
unsafe extern "C" {
	fn wl_proxy_marshal_flags(
		proxy: *mut c_void,
		opcode: u32,
		interface: *const wl_interface,
		version: u32,
		flags: u32,
		...
	) -> *mut c_void;
	fn wl_proxy_add_listener(
		proxy: *mut c_void,
		implementation: *const *const c_void,
		data: *mut c_void,
	) -> c_int;
	fn wl_proxy_get_version(proxy: *mut c_void) -> u32;
	fn wl_display_flush(display: *mut c_void) -> c_int;
	fn wl_display_roundtrip(display: *mut c_void) -> c_int;
	fn wl_display_dispatch_pending(display: *mut c_void) -> c_int;
	static wl_surface_interface: wl_interface;
	static wl_registry_interface: wl_interface;
}

/// `wl_display.get_registry`. libwayland only exports the generic proxy calls,
/// so the small per-protocol helpers are written out here.
const WL_DISPLAY_GET_REGISTRY: u32 = 1;
/// `wl_registry.bind`.
const WL_REGISTRY_BIND: u32 = 0;

const MANAGER_NAME: &[u8] = b"denial_insets_manager_v1\0";
const MANAGER_VERSION: u32 = 2;
/// `denial_insets_manager_v1.get_keyboard_inset`.
const GET_KEYBOARD_INSET: u32 = 2;

fn message(
	name: &'static [u8],
	signature: &'static [u8],
	types: *const *const wl_interface,
) -> wl_message {
	wl_message {
		name: name.as_ptr().cast(),
		signature: signature.as_ptr().cast(),
		types,
	}
}

/// Argument type table for one message, kept in a `Sync` wrapper because
/// libwayland wants a bare pointer array.
#[repr(transparent)]
struct TypeTable<const N: usize>([*const wl_interface; N]);

impl<const N: usize> TypeTable<N> {
	fn pointer(&self) -> *const *const wl_interface {
		self.0.as_ptr()
	}
}

unsafe impl<const N: usize> Send for TypeTable<N> {}
unsafe impl<const N: usize> Sync for TypeTable<N> {}

/// `denial_keyboard_inset_v1`: one destructor, one `inset(height, duration)` event.
fn inset_interface() -> &'static wl_interface {
	static INTERFACE: OnceLock<&'static wl_interface> = OnceLock::new();
	INTERFACE.get_or_init(|| {
		static MESSAGES: OnceLock<[wl_message; 2]> = OnceLock::new();
		let messages = MESSAGES.get_or_init(|| {
			static EVENT_TYPES: TypeTable<2> = TypeTable([std::ptr::null(), std::ptr::null()]);
			[
				message(b"destroy\0", b"\0", std::ptr::null()),
				message(b"inset\0", b"uu\0", EVENT_TYPES.pointer()),
			]
		});
		Box::leak(Box::new(wl_interface {
			name: b"denial_keyboard_inset_v1\0".as_ptr().cast(),
			version: MANAGER_VERSION as c_int,
			method_count: 1,
			methods: messages.as_ptr(),
			event_count: 1,
			events: unsafe { messages.as_ptr().add(1) },
		}))
	})
}

/// `denial_insets_manager_v1`: `set_self_managed`, `destroy`, `get_keyboard_inset`.
fn manager_interface() -> &'static wl_interface {
	static INTERFACE: OnceLock<&'static wl_interface> = OnceLock::new();
	INTERFACE.get_or_init(|| {
		static MESSAGES: OnceLock<[wl_message; 3]> = OnceLock::new();
		let messages = MESSAGES.get_or_init(|| {
			static SURFACE_TYPES: TypeTable<1> = TypeTable([&raw const wl_surface_interface]);
			static INSET_TYPES: OnceLock<TypeTable<2>> = OnceLock::new();
			let inset_types = INSET_TYPES.get_or_init(|| {
				TypeTable([
					inset_interface() as *const wl_interface,
					&raw const wl_surface_interface,
				])
			});
			[
				message(b"set_self_managed\0", b"o\0", SURFACE_TYPES.pointer()),
				message(b"destroy\0", b"\0", std::ptr::null()),
				message(b"get_keyboard_inset\0", b"no\0", inset_types.pointer()),
			]
		});
		Box::leak(Box::new(wl_interface {
			name: MANAGER_NAME.as_ptr().cast(),
			version: MANAGER_VERSION as c_int,
			method_count: 3,
			methods: messages.as_ptr(),
			event_count: 0,
			events: std::ptr::null(),
		}))
	})
}

/// What the attached surface needs to keep clear of the on-screen keyboard.
struct Shared {
	surface: *mut c_void,
	height: Arc<AtomicU32>,
	duration: Arc<AtomicU32>,
}

/// Live binding for one surface.
pub struct KeyboardInset {
	height: Arc<AtomicU32>,
	duration: Arc<AtomicU32>,
	display: *mut c_void,
}

impl KeyboardInset {
	/// Binds the manager on `display` and creates the inset object for
	/// `surface`. `None` when the compositor does not offer the global; the
	/// caller then behaves exactly as it did before.
	///
	/// `display` and `surface` must be the live Wayland objects owned by winit,
	/// and this must run on the thread that dispatches winit's event queue.
	/// The whole crate exists so the `unsafe` stays on this side of the
	/// workspace's `unsafe_code = "forbid"` boundary.
	pub fn attach(display: *mut c_void, surface: *mut c_void) -> Option<Self> {
		if display.is_null() || surface.is_null() {
			return None;
		}
		let height = Arc::new(AtomicU32::new(0));
		let duration = Arc::new(AtomicU32::new(0));
		let shared = Box::leak(Box::new(Shared {
			surface,
			height: Arc::clone(&height),
			duration: Arc::clone(&duration),
		})) as *mut Shared;
		let shared = shared as *mut c_void;

		unsafe {
			let display_ref = display;
			let registry = wl_proxy_marshal_flags(
				display_ref,
				WL_DISPLAY_GET_REGISTRY,
				&raw const wl_registry_interface,
				wl_proxy_get_version(display_ref),
				0,
				std::ptr::null_mut::<c_void>(),
			);
			detail(&format!("get_registry -> {registry:p}"));
			if registry.is_null() {
				return None;
			}
			static LISTENER: OnceLock<wl_registry_listener> = OnceLock::new();
			let listener = LISTENER.get_or_init(|| wl_registry_listener {
				global: registry_global,
				global_remove: registry_remove,
			});
			let added = wl_proxy_add_listener(
				registry,
				(listener as *const wl_registry_listener).cast(),
				shared,
			);
			detail(&format!("registry listener -> {added}"));
			if added < 0 {
				return None;
			}
			// The globals only arrive when the default queue is dispatched, and
			// winit dispatches before the first frame rather than after this
			// callback. Two blocking roundtrips do it here, while nothing else is
			// inside a dispatch: the first delivers the globals and binds the
			// manager, the second delivers the initial `inset` event.
			let globals = wl_display_roundtrip(display_ref);
			detail(&format!("roundtrip globals -> {globals}"));
			let initial = wl_display_roundtrip(display_ref);
			detail(&format!("roundtrip initial inset -> {initial}"));
			let _ = wl_display_flush(display_ref);
		}
		Some(Self {
			height,
			duration,
			display,
		})
	}

	/// Delivers events that arrived since the last frame.
	///
	/// winit dispatches its own `wl_event_queue`, and these proxies live on the
	/// display's *default* queue, so nothing would ever dispatch them after the
	/// startup roundtrips: the object was created, the initial `inset` arrived,
	/// and every later keyboard motion sat in the queue unseen. This dispatches
	/// only the default queue, so winit's handlers cannot be re-entered.
	pub fn pump(&self) {
		if self.display.is_null() {
			return;
		}
		unsafe {
			let _ = wl_display_dispatch_pending(self.display);
			let _ = wl_display_flush(self.display);
		}
	}

	/// Height the keyboard covers, in surface-logical pixels.
	pub fn height(&self) -> u32 {
		self.height.load(Ordering::Relaxed)
	}

	/// How long the shell animates the keyboard, in milliseconds.
	pub fn duration_ms(&self) -> u32 {
		self.duration.load(Ordering::Relaxed)
	}
}

/// One line per inset change; a handful per session, so it always prints.
fn trace(message: &str) {
	eprintln!("[denial-insets] {message}");
}

/// Steps of the binding itself, which only matter while it is being fixed.
fn detail(message: &str) {
	if std::env::var_os("SEREIN_WAYLAND_DEBUG").is_some() {
		eprintln!("[denial-insets] {message}");
	}
}

extern "C" fn registry_global(
	data: *mut c_void,
	registry: *mut c_void,
	name: u32,
	interface: *const c_char,
	version: u32,
) {
	if data.is_null() || interface.is_null() || version < MANAGER_VERSION {
		return;
	}
	let offered = unsafe { std::ffi::CStr::from_ptr(interface) };
	let wanted = unsafe { std::ffi::CStr::from_ptr(MANAGER_NAME.as_ptr().cast()) };
	if offered != wanted {
		return;
	}
	let shared = data as *mut Shared;
	detail("global seen: denial_insets_manager_v1");
	unsafe {
		let manager = wl_proxy_marshal_flags(
			registry,
			WL_REGISTRY_BIND,
			manager_interface() as *const wl_interface,
			wl_proxy_get_version(registry),
			0,
			name,
			MANAGER_NAME.as_ptr().cast::<c_char>(),
			MANAGER_VERSION,
			std::ptr::null_mut::<c_void>(),
		);
		detail(&format!("bind -> {manager:p}"));
		if manager.is_null() {
			return;
		}
		let inset = wl_proxy_marshal_flags(
			manager,
			GET_KEYBOARD_INSET,
			inset_interface() as *const wl_interface,
			wl_proxy_get_version(manager),
			0,
			std::ptr::null_mut::<c_void>(),
			(*shared).surface,
		);
		detail(&format!("inset object -> {inset:p}"));
		if inset.is_null() {
			return;
		}
		static LISTENER: OnceLock<inset_listener> = OnceLock::new();
		let listener = LISTENER.get_or_init(|| inset_listener {
			inset: keyboard_inset,
		});
		let _ = wl_proxy_add_listener(inset, (listener as *const inset_listener).cast(), data);
	}
}

extern "C" fn registry_remove(_data: *mut c_void, _registry: *mut c_void, _name: u32) {}

extern "C" fn keyboard_inset(data: *mut c_void, _object: *mut c_void, height: u32, duration: u32) {
	if data.is_null() {
		return;
	}
	let shared = unsafe { &*(data as *const Shared) };
	trace(&format!("inset event: height={height} duration={duration}"));
	shared.height.store(height, Ordering::Relaxed);
	shared.duration.store(duration, Ordering::Relaxed);
}
