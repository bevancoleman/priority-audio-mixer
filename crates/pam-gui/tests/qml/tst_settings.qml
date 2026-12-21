import QtQuick
import QtTest
import "fixtures.js" as Fixtures
import "tree.js" as Tree

PageTestCase {
    name: "SettingsPage"
    pageFile: "SettingsPage.qml"
    withPrefs: true

    function test_the_switches_show_and_change_the_preferences() {
        open(Fixtures.status())
        const tray = Tree.findButton(page, "Keep running in the tray")
        const log = Tree.findButton(page, "Show the activity log")
        verify(tray.checked)
        verify(!log.checked)
        mouseClick(tray)
        compare(host.prefs.closeToTray, false)
        mouseClick(log)
        compare(host.prefs.showLog, true)
    }

    function test_run_the_setup_again_opens_the_setup() {
        open(Fixtures.status())
        mouseClick(Tree.findButton(page, "Run the setup again"))
        compare(host.setupShown, 1)
    }

    function test_with_nothing_ignored_it_says_how_to_ignore_something() {
        open(Fixtures.status())
        verify(Tree.findText(page, "None. Use Ignore on a program"))
        compare(Tree.findButton(page, "List again"), null)
    }

    function test_an_ignored_program_can_be_listed_again() {
        open(Fixtures.status({ ignored: ["speech-dispatcher", "espeak"] }))
        compare(Tree.findText(page, "None. Use Ignore on a program"), null)
        verify(Tree.findText(page, "speech-dispatcher"))
        verify(Tree.findText(page, "espeak"))
        mouseClick(Tree.findButton(page, "List again"))
        compare(backend.called("ignoreProgram"), [["ignoreProgram", "speech-dispatcher", false]])
    }

    function test_with_no_daemon_the_page_still_opens() {
        open(null, { connected: false })
        verify(Tree.findText(page, "None. Use Ignore on a program"))
    }

}
