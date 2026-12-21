import QtCore
import QtQuick
import org.kde.kirigami as Kirigami
import io.github.bevancoleman.pam

Kirigami.ApplicationWindow {
    id: root

    title: "Priority Audio Mixer"
    minimumWidth: Kirigami.Units.gridUnit * 28
    minimumHeight: Kirigami.Units.gridUnit * 20
    // `--size 828x1100` opens at that size, which is how a picture can show a whole long page.
    readonly property var wantedSize: {
        const args = Qt.application.arguments
        const i = args.indexOf("--size")
        const m = i >= 0 && i + 1 < args.length ? /^(\d+)x(\d+)$/.exec(args[i + 1]) : null
        return m ? [parseInt(m[1]), parseInt(m[2])] : null
    }
    width: wantedSize ? wantedSize[0] : Kirigami.Units.gridUnit * 46
    height: wantedSize ? wantedSize[1] : Kirigami.Units.gridUnit * 32
    visible: true

    Backend {
        id: backend
        Component.onCompleted: start()
    }

    // What the daemon says, parsed once for every page.
    readonly property var status: backend.statusJson.length > 0 ? JSON.parse(backend.statusJson) : null
    readonly property var findings: backend.findingsJson.length > 0 ? JSON.parse(backend.findingsJson) : []

    readonly property var levels: backend.levelsJson.length > 0 ? JSON.parse(backend.levelsJson) : ({})

    // The window's own preferences. The daemon's settings stay in the daemon's config file.
    Settings {
        id: prefs
        location: StandardPaths.writableLocation(StandardPaths.ConfigLocation) + "/priority-audio-mixer/gui.conf"
        property bool showLog: false
    }

    // The page on screen. A page is made when it is opened and thrown away when another is,
    // so a page that is not showing does no work (the Log page, for one, stops asking the
    // daemon for lines).
    property Item current: null
    function show(component, props) {
        const old = current
        pageStack.clear()
        current = component.createObject(root.contentItem, props || ({}))
        pageStack.push(current)
        if (old) old.destroy(400)
    }

    // Turning the log off while looking at it goes back to the first page.
    Connections {
        target: prefs
        function onShowLogChanged() {
            if (!prefs.showLog && root.pageStack.currentItem && root.pageStack.currentItem.objectName === "logPage")
                root.show(nowPage, { backend: backend })
        }
    }

    globalDrawer: Kirigami.GlobalDrawer {
        title: "Priority Audio Mixer"
        titleIcon: "audio-volume-high"
        isMenu: !root.wideScreen
        actions: [
            Kirigami.Action {
                text: "Now"
                icon.name: "view-media-equalizer"
                onTriggered: root.show(nowPage, { backend: backend })
            },
            Kirigami.Action {
                text: "Speech detection"
                icon.name: "audio-input-microphone"
                onTriggered: root.show(speechPage, { backend: backend })
            },
            Kirigami.Action {
                text: "Ducking"
                icon.name: "audio-volume-low"
                onTriggered: root.show(duckingPage, { backend: backend })
            },
            Kirigami.Action {
                text: "Hotkeys"
                icon.name: "preferences-desktop-keyboard-shortcut"
                onTriggered: root.show(hotkeysPage, { backend: backend })
            },
            Kirigami.Action {
                text: "Log"
                icon.name: "text-x-log"
                visible: prefs.showLog
                onTriggered: root.show(logPage, { backend: backend })
            },
            Kirigami.Action {
                text: "Settings"
                icon.name: "configure"
                onTriggered: root.show(settingsPage, { prefs: prefs, backend: backend })
            }
        ]
    }

    Component { id: nowPage; NowPage {} }
    Component { id: logPage; LogPage { objectName: "logPage" } }
    Component { id: settingsPage; SettingsPage {} }
    Component { id: speechPage; SpeechPage {} }
    Component { id: duckingPage; DuckingPage {} }
    Component { id: hotkeysPage; HotkeysPage {} }


    // A change the daemon refused (a value out of range, say) is told to the user, not dropped.
    Connections {
        target: backend
        function onLastErrorChanged() {
            if (backend.connected && backend.lastError.length > 0)
                root.showPassiveNotification(backend.lastError)
        }
    }

    // `pam-gui --page log` opens that page first (now, log, speech, ducking, hotkeys or settings). For the tests, and for
    // a shortcut that opens straight to a page.
    Component.onCompleted: {
        const args = Qt.application.arguments
        const i = args.indexOf("--page")
        const wanted = i >= 0 && i + 1 < args.length ? args[i + 1] : ""
        if (wanted === "log") {
            prefs.showLog = true
            show(logPage, { backend: backend })
        } else if (wanted === "speech") {
            show(speechPage, { backend: backend })
        } else if (wanted === "ducking") {
            show(duckingPage, { backend: backend })
        } else if (wanted === "hotkeys") {
            show(hotkeysPage, { backend: backend })
        } else if (wanted === "settings") {
            show(settingsPage, { prefs: prefs, backend: backend })
        } else {
            show(nowPage, { backend: backend })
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

    // `pam-gui --screenshot out.png` saves a picture of the window after 2.5 s and quits. It works
    // with no screen (QT_QPA_PLATFORM=offscreen), so the layout can be looked at from a script.
    readonly property string screenshotPath: {
        const args = Qt.application.arguments
        const i = args.indexOf("--screenshot")
        return i >= 0 && i + 1 < args.length ? args[i + 1] : ""
    }
    Timer {
        running: root.screenshotPath !== ""
        interval: 2500
        onTriggered: root.pageStack.grabToImage(function (result) {
            console.log("screenshot " + (result.saveToFile(root.screenshotPath) ? "saved" : "FAILED"))
            Qt.quit()
        })
    }
}
