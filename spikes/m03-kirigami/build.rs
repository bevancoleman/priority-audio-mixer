use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new("io.pam.spike").qml_file("qml/main.qml"),
    )
    .files(["src/model.rs"])
    .build();
}
