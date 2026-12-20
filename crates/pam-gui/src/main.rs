//! `pam-gui`: the Kirigami window for `pamd`. It never edits the config file: it asks the
//! daemon over D-Bus and redraws from what the daemon says.

mod backend;
mod worker;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

fn main() {
    let mut app = QGuiApplication::new();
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
