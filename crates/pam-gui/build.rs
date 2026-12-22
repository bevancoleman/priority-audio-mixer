use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(
        QmlModule::new("io.github.bevancoleman.pam")
            .qml_files([
                "qml/Main.qml",
                "qml/NowPage.qml",
                "qml/LogPage.qml",
                "qml/SettingsPage.qml",
                "qml/SpeechPage.qml",
                "qml/DuckingPage.qml",
                "qml/HotkeysPage.qml",
                "qml/SetupPage.qml",
            ])
            .qml_file(QmlFile::from("qml/Format.qml").singleton(true)),
    )
    .files(["src/backend.rs"])
    .qrc("resources.qrc")
    // The tray icon and its menu need widgets (see src/qapp.cpp).
    .qt_module("Widgets");
    // SAFETY: this only adds one source file to the C++ build; no flag or setting is changed.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.file("src/qapp.cpp");
        })
    };
    builder.build();
}
