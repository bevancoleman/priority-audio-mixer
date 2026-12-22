import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "LogPage"
    pageFile: "LogPage.qml"

    function lines() {
        return JSON.stringify([
            { seq: 1, time_ms: 1000, level: "INFO", text: "speech started on mumble" },
            { seq: 2, time_ms: 2000, level: "DEBUG", text: "polling" },
            { seq: 3, time_ms: 3000, level: "WARN", text: "volume was changed by another program" },
            { seq: 4, time_ms: 4000, level: "ERROR", text: "lost the audio server" }
        ])
    }

    function shownTexts() {
        return page.shown.map(l => l.text)
    }

    function test_it_asks_for_the_log_while_open_and_stops_when_closed() {
        open(null)
        compare(backend.called("watchLog"), [["watchLog", true]])
        // Detached first: the window's page stack would otherwise keep the page alive.
        page.parent = null
        page.destroy()
        tryVerify(() => backend.called("watchLog").length === 2)
        compare(backend.called("watchLog")[1], ["watchLog", false], "stopped on the way out")
    }

    function test_by_default_everything_but_debug_is_shown_in_time_order() {
        open(null, { logJson: lines() })
        compare(shownTexts(), ["speech started on mumble", "volume was changed by another program", "lost the audio server"])
    }

    function test_the_level_box_narrows_or_widens_what_is_shown() {
        open(null, { logJson: lines() })
        const box = Tree.findAll(page.header, i => i.model !== undefined && i.textRole === "text")[0]
        verify(box, "the level box")
        box.currentIndex = 0
        compare(shownTexts(), ["lost the audio server"])
        box.currentIndex = 1
        compare(shownTexts(), ["volume was changed by another program", "lost the audio server"])
        box.currentIndex = 3
        compare(page.shown.length, 4)
    }

    function test_searching_filters_without_regard_to_case() {
        open(null, { logJson: lines() })
        const search = Tree.findAll(page.header, i => i.placeholderText === "Search the log")[0]
        search.text = "MUMBLE"
        compare(shownTexts(), ["speech started on mumble"])
        search.text = "nothing like this"
        compare(shownTexts(), [])
        verify(Tree.findText(page, "No lines match"))
    }

    function test_the_empty_log_says_why_it_is_empty() {
        open(null)
        verify(Tree.findText(page, "Nothing has been logged yet"))
        backend.connected = false
        verify(Tree.findText(page, "The daemon is not running"))
    }

    function test_a_line_shows_its_level_and_text() {
        open(null)
        const text = page.format({ time_ms: 0, level: "WARN", text: "careful" })
        verify(/^\d\d:\d\d:\d\d  WARN   careful$/.test(text), text)
    }

    function test_copy_says_how_many_lines_were_copied() {
        open(null, { logJson: lines() })
        mouseClick(Tree.findButton(page.header, "Copy"))
        compare(host.notifications, ["Copied 3 lines"])
    }

}
