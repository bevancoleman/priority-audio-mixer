//! `pam-gui`: the Kirigami window for `pamd`. It never edits the config file: it asks the
//! daemon over D-Bus and redraws from what the daemon says.

mod backend;
mod instance;
mod launch;
mod tune;
mod worker;

use std::ffi::{CString, c_char, c_int};

use cxx_qt_lib::{QQmlApplicationEngine, QQuickStyle, QString, QUrl};

// The `QApplication` lives in `src/qapp.cpp`: cxx-qt-lib only wraps QGuiApplication, and the tray
// icon's menu needs widgets.
unsafe extern "C" {
    fn pam_app_new(argc: c_int, argv: *const *const c_char);
    fn pam_app_exec() -> c_int;
    fn pam_app_drop();
}

/// Owns the `QApplication`. Dropped after the QML engine, which must not outlive it.
struct App;

impl App {
    fn new() -> Self {
        // An argument with an interior NUL cannot come from a command line, so none is lost.
        let owned: Vec<CString> = std::env::args()
            .filter_map(|a| CString::new(a).ok())
            .collect();
        let pointers: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        let count = c_int::try_from(pointers.len()).unwrap_or(0);
        // SAFETY: `pointers` holds `count` NUL-terminated strings that stay alive for the call,
        // and the C++ side copies them before it returns.
        unsafe { pam_app_new(count, pointers.as_ptr()) };
        Self
    }

    fn exec() {
        // SAFETY: the QApplication was made by `App::new` on this thread.
        unsafe { pam_app_exec() };
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // SAFETY: only `App::new` creates one, and it is dropped once.
        unsafe { pam_app_drop() };
    }
}

/// Only a plain launch is held to one window. A launch with options (the tests, `--page`) is
/// left alone so it never raises, or is stopped by, a window someone is using; setting
/// `PAM_GUI_SINGLE` makes the tests use the same check.
fn wants_single_instance() -> bool {
    std::env::args().len() <= 1 || std::env::var_os("PAM_GUI_SINGLE").is_some()
}

fn main() {
    if wants_single_instance() && matches!(instance::claim(), instance::Outcome::AlreadyOpen) {
        return;
    }
    let _app = App::new();
    // Kirigami's own guidance: on the desktop use the KDE style, so controls take the colour
    // scheme (the default is Fusion, which draws a selected list row unreadably in some
    // schemes). Someone who set a style themselves keeps it. Must come before any QML loads.
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
        QQuickStyle::set_fallback_style(&QString::from("Fusion"));
    }
    if std::env::var_os("PAM_GUI_DEBUG").is_some() {
        eprintln!("qt quick style: {}", QQuickStyle::name());
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from(
            "qrc:/qt/qml/io/github/bevancoleman/pam/qml/Main.qml",
        ));
    }
    App::exec();
}
