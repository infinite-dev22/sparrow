//! In-IDE Flutter previews and simulated device controls.
mod device;
mod files;
mod renderer;
mod screen;
mod server;
mod session;
mod view;
mod web_setup;

pub use view::panel;

/// Logical portrait sizes for the generic phone frames in the device catalog.
pub(super) fn generic_phone_viewport(ios: bool) -> (u32, u32) {
    let id = if ios { "generic-ios-phone" } else { "generic-android-phone" };
    device::devices()
        .iter()
        .find(|device| device.id == id)
        .expect("the built-in catalog includes both generic phone presets")
        .display
        .logical
}
