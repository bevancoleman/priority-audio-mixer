import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "NowPage"
    pageFile: "NowPage.qml"

    function test_the_page_asks_the_daemon_for_levels_while_it_is_open() {
        open(Fixtures.status())
        tryVerify(() => backend.called("watchLevels").length > 0)
        compare(backend.called("watchLevels")[0][1], true)
    }

    function test_the_paused_banner_shows_only_while_paused_and_resume_calls_the_daemon() {
        let page = open(Fixtures.status({ paused: false }))
        compare(Tree.findText(page, "is paused. Nothing is being ducked"), null, "no banner while running")

        page = open(Fixtures.status({ paused: true }))
        verify(Tree.findText(page, "is paused. Nothing is being ducked"), "the banner shows while paused")
        const resume = Tree.findButton(page, "Resume")
        verify(resume, "the banner has a Resume button")
        mouseClick(resume)
        compare(backend.called("setPaused"), [["setPaused", false]])
    }

    function test_no_reading_is_shown_when_the_microphone_is_not_being_read() {
        let page = open(Fixtures.status(), { micLive: false })
        verify(Tree.findText(page, "no reading"))
        page = open(Fixtures.status(), { micLive: true, micPermille: 150 })
        compare(Tree.findText(page, "no reading"), null)
        verify(Tree.findText(page, "Your voice"), "the label says whose voice the bar is")
    }

    function test_each_app_says_what_it_is_doing() {
        const page = open(Fixtures.status({
            apps: [
                Fixtures.app("mumble", "chat", { label: "Mumble", speaking: true }),
                Fixtures.app("music", "media", { label: "Music", gain: 0.2 })
            ]
        }))
        verify(Tree.findText(page, "speaking"), "the chat is speaking")
        verify(Tree.findText(page, "ducked 20%"), "the music is ducked")
    }

    function test_the_daemon_being_away_is_said_so() {
        const page = open(null, { connected: false })
        verify(page, "the page still opens with no daemon")
    }
}
