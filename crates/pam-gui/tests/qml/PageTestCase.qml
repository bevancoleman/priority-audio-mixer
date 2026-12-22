import QtQuick
import QtTest

// The common part of a page test: open the page in a `PageHost` with the daemon's state, then
// look at it through `page`, `host` and `backend` (the mock, which records what the page asks).
TestCase {
    id: test
    when: windowShown
    width: 900
    height: 700

    // The page's file in `qml/`, and whether it takes the window's `prefs`.
    property string pageFile
    property bool withPrefs: false

    Component { id: hostComponent; PageHost {} }

    property var host
    property var backend
    property var page

    // Open the page with `status` as what the daemon said (null for no daemon) and `backendProps`
    // set on the mock. Opening again replaces the first window.
    function open(status, backendProps) {
        host = createTemporaryObject(hostComponent, test, {
            source: "../qml/" + pageFile, withPrefs: withPrefs, status: status
        })
        verify(host, "the host window loads")
        verify(host.page, "the page loads")
        backend = host.backend
        page = host.page
        for (const key in (backendProps || {})) backend[key] = backendProps[key]
        host.show()
        waitForRendering(host.contentItem)
        return page
    }
}
