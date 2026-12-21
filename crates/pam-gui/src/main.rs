//! `pam-gui`: the Kirigami window for `pamd`. It never edits the config file: it asks the
//! daemon over D-Bus and redraws from what the daemon says.

mod backend;
mod launch;
mod tune;
mod worker;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};

fn main() {
    let mut app = QGuiApplication::new();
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
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
