use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(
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
    .build();
}
