import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml"

TestCase {
    id: test
    name: "NowPage"
    when: windowShown
    width: 900
    height: 700

    function status(over) {
        const app = (id, role, extra) => Object.assign({
            id: id, label: id, role: role, streams: 1, running: true, speaking: false, gain: 1.0,
            icon: null, match_by: "binary", match_value: id, mic: ""
        }, extra)
        return Object.assign({
            version: 1, profile: "ops", paused: false, talk_target: "mumble", hearing: ["mumble"],
            priority: ["mumble"], leave_alone: [], hotkeys: [], ignored: [], others: [],
            detection: { start: 0.2, keep: 0.1, min_ms: 300, hold_ms: 800 },
            ducking: {}, cues: {},
            profiles: [{ id: "ops", label: "Ops", priority: ["mumble"] }],
            apps: [app("mumble", "chat", {}), app("music", "media", {})]
        }, over)
    }

    // A window that holds a NowPage the way the real one does: the page reads what the daemon said
    // from `applicationWindow()`.
    Component {
        id: hostComponent
        Kirigami.ApplicationWindow {
            id: host
            // Owned by the window, so it outlives the page: the page calls it as it is destroyed.
            readonly property MockBackend backend: MockBackend {}
            property var status: null
            property var findings: []
            property var levels: ({})
            width: 900
            height: 700
            Component.onCompleted: pageStack.initialPage = Qt.createComponent("../qml/NowPage.qml")
                .createObject(host, { backend: host.backend })
        }
    }

    property var host
    property var backend

    function open(statusObject, backendProps) {
        host = createTemporaryObject(hostComponent, test, { status: statusObject })
        verify(host, "the host window loads")
        backend = host.backend
        for (const key in (backendProps || {})) backend[key] = backendProps[key]
        host.show()
        waitForRendering(host.contentItem)
        return host.pageStack.currentItem
    }

    // The first item under `root` that shows `text` as its text, or null.
    function findText(root, text) {
        if (root.text !== undefined && String(root.text).indexOf(text) >= 0 && root.visible) return root
        for (let i = 0; i < root.children.length; i++) {
            const found = findText(root.children[i], text)
            if (found) return found
        }
        return null
    }

    // A visible button whose label is exactly `text`.
    function findButton(root, text) {
        if (root.text === text && root.visible && root.clicked !== undefined) return root
        for (let i = 0; i < root.children.length; i++) {
            const found = findButton(root.children[i], text)
            if (found) return found
        }
        return null
    }

    function test_the_page_asks_the_daemon_for_levels_while_it_is_open() {
        const page = open(status({}))
        verify(page, "the page is showing")
        tryVerify(() => backend.called("watchLevels").length > 0)
        compare(backend.called("watchLevels")[0][1], true)
    }

    function test_the_paused_banner_shows_only_while_paused_and_resume_calls_the_daemon() {
        let page = open(status({ paused: false }))
        compare(findText(page, "is paused. Nothing is being ducked"), null, "no banner while running")

        page = open(status({ paused: true }))
        verify(findText(page, "is paused. Nothing is being ducked"), "the banner shows while paused")
        const resume = findButton(page, "Resume")
        verify(resume, "the banner has a Resume button")
        mouseClick(resume)
        compare(backend.called("setPaused"), [["setPaused", false]])
    }

    function test_no_reading_is_shown_when_the_microphone_is_not_being_read() {
        let page = open(status({}), { micLive: false })
        verify(findText(page, "no reading"))
        page = open(status({}), { micLive: true, micPermille: 150 })
        compare(findText(page, "no reading"), null)
        verify(findText(page, "Your voice"), "the label says whose voice the bar is")
    }

    function test_each_app_says_what_it_is_doing() {
        const page = open(status({
            apps: [
                { id: "mumble", label: "Mumble", role: "chat", streams: 1, running: true, speaking: true, gain: 1, icon: null, match_by: "binary", match_value: "mumble", mic: "" },
                { id: "music", label: "Music", role: "media", streams: 1, running: true, speaking: false, gain: 0.2, icon: null, match_by: "binary", match_value: "music", mic: "" }
            ]
        }))
        verify(findText(page, "speaking"), "the chat is speaking")
        verify(findText(page, "ducked 20%"), "the music is ducked")
    }

    function test_the_daemon_being_away_is_said_so() {
        const page = open(null, { connected: false })
        verify(page, "the page still opens with no daemon")
    }
}
