import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.pam.spike

Kirigami.ApplicationWindow {
    id: root
    width: 480; height: 320
    visible: true
    title: "M0.3 spike"

    Backend { id: backend }

    pageStack.initialPage: Kirigami.ScrollablePage {
        title: "Now"
        ListView {
            model: ["Mumble", "Discord", "Game", "Media"]
            delegate: QQC2.ItemDelegate { text: modelData; width: ListView.view.width }
            header: QQC2.Label { text: "count from Rust: " + backend.count }
        }
    }

    Timer { interval: 500; running: true; onTriggered: backend.increment() }
    Timer {
        interval: 1500; running: true
        onTriggered: { console.log("RESULT count=" + backend.count); Qt.quit() }
    }
}
