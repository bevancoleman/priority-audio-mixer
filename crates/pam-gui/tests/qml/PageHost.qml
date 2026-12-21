import QtQuick
import org.kde.kirigami as Kirigami

// A window to put one page in, the way the real one does: the pages reach back to it through
// `applicationWindow()` for what the daemon said, for notifications, and to switch pages.
// The mock backend belongs to the window, so it outlives the page, which calls it as it is
// destroyed.
Kirigami.ApplicationWindow {
    id: host

    // The page to open, and what it needs besides `backend`.
    property url source
    property var pageProps: ({})
    // Pass the window's `prefs` to the page too (Settings and Setup take them).
    property bool withPrefs: false

    readonly property MockBackend backend: MockBackend {}
    // What the real window reads from the backend and parses.
    property var status: null
    property var findings: []
    property var levels: ({})
    readonly property QtObject prefs: QtObject {
        property bool closeToTray: true
        property bool showLog: false
        property bool firstRunDone: false
    }

    // What the pages asked the window to do.
    property var notifications: []
    property int setupShown: 0
    property int quits: 0
    function showPassiveNotification(message) { notifications = notifications.concat([message]) }
    function showSetup() { setupShown++ }
    function quitApp() { quits++ }

    property Item page: null

    width: 900
    height: 700

    Component.onCompleted: {
        const component = Qt.createComponent(source)
        if (component.status !== Component.Ready) {
            console.error("cannot load " + source + ": " + component.errorString())
            return
        }
        const props = Object.assign({ backend: backend }, pageProps)
        if (withPrefs) props.prefs = prefs
        pageStack.initialPage = component.createObject(host, props)
        page = pageStack.initialPage
    }
}
