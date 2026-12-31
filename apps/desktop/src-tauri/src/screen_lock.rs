//! Locks the vault when the screen locks or the computer goes to sleep.
//!
//! systemd-logind announces both on the system bus. Where it is missing, a sleep is still noticed
//! by the clocks (`AutoLock::notice_sleep`).

use std::os::unix::fs::MetadataExt as _;

use gtk::gio;
use gtk::glib::{Variant, VariantDict, VariantTy};
use tauri::{AppHandle, Manager as _};

use crate::AppState;

const LOGIND: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";

/// Listen for as long as the app runs.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |bus| match bus {
            Ok(bus) => subscribe(&bus, &app),
            Err(e) => tracing::warn!(error = %e, "no system bus, so no lock with the screen"),
        },
    );
}

fn subscribe(bus: &gio::DBusConnection, app: &AppHandle) {
    let on_sleep = app.clone();
    let sleep = bus.subscribe_to_signal(
        Some(LOGIND),
        Some("org.freedesktop.login1.Manager"),
        Some("PrepareForSleep"),
        None,
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            if signal.parameters.child_value(0).get::<bool>() == Some(true) {
                lock(&on_sleep);
            }
        },
    );
    let on_lock = app.clone();
    let screen = bus.subscribe_to_signal(
        Some(LOGIND),
        Some("org.freedesktop.DBus.Properties"),
        Some("PropertiesChanged"),
        None,
        Some(SESSION),
        gio::DBusSignalFlags::NONE,
        move |signal| {
            if screen_was_locked(signal.parameters) {
                lock_if_mine(signal.connection, signal.object_path, &on_lock);
            }
        },
    );
    // Dropping a subscription ends it.
    std::mem::forget((sleep, screen));
}

/// Whether a `PropertiesChanged` signal says that a session is now locked.
fn screen_was_locked(parameters: &Variant) -> bool {
    parameters
        .try_child_value(1)
        .filter(|changed| changed.is_type(VariantTy::VARDICT))
        .and_then(|changed| VariantDict::new(Some(&changed)).lookup("LockedHint").ok()?)
        == Some(true)
}

/// Somebody else's session on the same computer is not a reason.
fn lock_if_mine(bus: &gio::DBusConnection, session: &str, app: &AppHandle) {
    let app = app.clone();
    bus.call(
        Some(LOGIND),
        session,
        "org.freedesktop.DBus.Properties",
        "Get",
        Some(&(SESSION, "User").into()),
        None,
        gio::DBusCallFlags::NONE,
        2000,
        None::<&gio::Cancellable>,
        move |answer| {
            // `(v)` around `(uo)`: the user's number and object.
            let owner = answer.ok().and_then(|a| {
                a.try_child_value(0)?
                    .as_variant()?
                    .try_child_value(0)?
                    .get::<u32>()
            });
            let me = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();
            // Not knowing is no reason to stay open.
            if owner.is_none() || owner == me {
                lock(&app);
            }
        },
    );
}

fn lock(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if !state.lock_policy().is_ok_and(|p| p.with_screen) {
            return;
        }
        if let Err(e) = crate::lock_now(&state).await {
            tracing::error!(error = %e, "couldn't lock with the screen");
        }
        // The page asks for the state now and then. Now is better.
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.eval("window.dispatchEvent(new Event('acorn:locked'))");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::glib::prelude::*;

    #[test]
    fn only_a_session_that_became_locked_counts() {
        let signal = |key: &str, value: bool| {
            let changed = VariantDict::new(None);
            changed.insert(key, value);
            Variant::tuple_from_iter([
                SESSION.to_variant(),
                changed.end(),
                Vec::<String>::new().to_variant(),
            ])
        };
        assert!(screen_was_locked(&signal("LockedHint", true)));
        assert!(!screen_was_locked(&signal("LockedHint", false)));
        assert!(!screen_was_locked(&signal("IdleHint", true)));
        assert!(!screen_was_locked(&().to_variant()));
    }
}
