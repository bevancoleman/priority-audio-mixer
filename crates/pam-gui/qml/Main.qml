import QtCore
import QtQuick
import Qt.labs.platform as Platform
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
        // Closing the window leaves the app running in the tray. Off: closing quits.
        property bool closeToTray: true
        // The guided setup has been finished or skipped. Settings can run it again.
        property bool firstRunDone: false
    }

    // The tray icon: left click shows or hides the window; the menu pauses ducking, switches
    // profile and quits. `--assume-tray` is for the tests, which have no tray to put it in.
    readonly property bool assumeTray: Qt.application.arguments.indexOf("--assume-tray") >= 0
    readonly property bool trayUsable: tray.available || assumeTray

    // Quitting asks every window to close, and the close handler below hides the window into the
    // tray instead. So anything that means to quit says so first.
    property bool quitting: false
    function quitApp() {
        quitting = true
        Qt.quit()
    }

    function showWindow() {
        // Not `show()`: this window has its own function of that name, for pages.
        root.visible = true
        root.raise()
        root.requestActivate()
    }

    Platform.SystemTrayIcon {
        id: tray
        visible: prefs.closeToTray && tray.available
        icon.name: "priority-audio-mixer"
        icon.source: "qrc:/icons/priority-audio-mixer.svg"
        tooltip: root.status
            ? "Priority Audio Mixer: " + (root.status.paused ? "paused" : root.status.profile + " profile")
            : "Priority Audio Mixer: pamd is not running"
        onActivated: reason => {
            if (reason === Platform.SystemTrayIcon.Trigger) {
                if (root.visible) root.hide()
                else root.showWindow()
            }
        }
        menu: Platform.Menu {
            id: trayMenu
            Platform.MenuItem {
                text: root.visible ? "Hide the window" : "Show the window"
                onTriggered: root.visible ? root.hide() : root.showWindow()
            }
            Platform.MenuSeparator {}
            Platform.MenuItem {
                text: "Pause the mixer"
                checkable: true
                checked: root.status ? root.status.paused : false
                enabled: backend.connected
                onTriggered: backend.setPaused(!(root.status && root.status.paused))
            }
            Platform.MenuSeparator {}
            Platform.MenuItem {
                text: backend.connected ? "Stop the background service" : "Start the background service"
                onTriggered: {
                    const why = backend.connected ? backend.stopDaemon() : backend.startDaemon()
                    if (why.length > 0) root.showPassiveNotification(why)
                }
            }
            Platform.MenuItem {
                text: "Quit"
                onTriggered: root.quitApp()
            }
        }
    }

    // One entry per profile, after "Pause the mixer" and before the last separator.
    Instantiator {
        model: root.status && root.status.profiles ? root.status.profiles : []
        delegate: Platform.MenuItem {
            required property var modelData
            text: "Profile: " + modelData.label
            checkable: true
            checked: root.status ? root.status.profile === modelData.id : false
            onTriggered: backend.setProfile(modelData.id)
        }
        onObjectAdded: (index, object) => trayMenu.insertItem(3 + index, object)
        onObjectRemoved: (index, object) => trayMenu.removeItem(object)
    }

    // A second launch asks this window to show itself instead of opening another.
    Connections {
        target: backend
        function onRaiseSeqChanged() {
            console.info("shown by another launch")
            root.showWindow()
        }
    }

    // Closing hides the window into the tray, unless that is turned off or there is no tray.
    onClosing: close => {
        if (prefs.closeToTray && root.trayUsable && !root.quitting) {
            close.accepted = false
            root.hide()
        } else {
            root.quitApp()
        }
    }

    // `--selftest-close` closes the window the way its close button does, then says what happened.
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-close") >= 0
        interval: 1500
        onTriggered: {
            root.close()
            console.log("after close: visible=" + root.visible)
        }
    }
    Timer {
        running: Qt.application.arguments.indexOf("--selftest-close") >= 0
        interval: 2500
        onTriggered: { console.log("still running: visible=" + root.visible); root.showWindow(); console.log("shown again: visible=" + root.visible); root.quitApp() }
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
    Component { id: setupPage; SetupPage {} }

    function showSetup() {
        show(setupPage, { backend: backend, prefs: prefs })
        current.finished.connect(next => show(next === "speech" ? speechPage : nowPage, { backend: backend }))
    }

    // The first time the daemon answers on a plain launch, offer the guided setup. A launch with
    // any option (a test, or --page) goes where it was told instead.
    property bool setupChecked: false
    onStatusChanged: {
        if (setupChecked || !status) return
        setupChecked = true
        if (!prefs.firstRunDone && Qt.application.arguments.length <= 1) showSetup()
    }


    // A change the daemon refused (a value out of range, say) is told to the user, not dropped.
    Connections {
        target: backend
        function onLastErrorChanged() {
            if (backend.connected && backend.lastError.length > 0)
                root.showPassiveNotification(backend.lastError)
        }
    }

    // `pam-gui --page log` opens that page first (now, log, speech, ducking, hotkeys, setup or settings). For the tests, and for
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
        } else if (wanted === "setup") {
            showSetup()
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
        onTriggered: root.quitApp()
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
            root.quitApp()
        })
    }
}
