import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import io.github.bevancoleman.pam

Kirigami.ApplicationWindow {
    id: root

    title: "Priority Audio Mixer"
    minimumWidth: Kirigami.Units.gridUnit * 28
    minimumHeight: Kirigami.Units.gridUnit * 20
    width: Kirigami.Units.gridUnit * 46
    height: Kirigami.Units.gridUnit * 32
    visible: true

    Backend {
        id: backend
        Component.onCompleted: start()
    }

    // What the daemon says, parsed once for every page.
    readonly property var status: backend.statusJson.length > 0 ? JSON.parse(backend.statusJson) : null
    readonly property var findings: backend.findingsJson.length > 0 ? JSON.parse(backend.findingsJson) : []

    globalDrawer: Kirigami.GlobalDrawer {
        title: "Priority Audio Mixer"
        titleIcon: "audio-volume-high"
        isMenu: !root.wideScreen
        actions: [
            Kirigami.Action {
                text: "Now"
                icon.name: "view-media-equalizer"
                checked: true
            }
        ]
    }

    pageStack.initialPage: NowPage {
        backend: backend
        status: root.status
        findings: root.findings
    }

    // A change the daemon refused (a value out of range, say) is told to the user, not dropped.
    Connections {
        target: backend
        function onLastErrorChanged() {
            if (backend.connected && backend.lastError.length > 0)
                root.showPassiveNotification(backend.lastError)
        }
    }

    // `pam-gui --quit-after-ms 3000` exits by itself: how the tests check that the pages load
    // without a person looking at them.
    readonly property int quitAfter: {
        const args = Qt.application.arguments
        const i = args.indexOf("--quit-after-ms")
        return i >= 0 && i + 1 < args.length ? parseInt(args[i + 1]) : 0
    }
    Timer {
        running: root.quitAfter > 0
        interval: root.quitAfter
        onTriggered: Qt.quit()
    }
}
