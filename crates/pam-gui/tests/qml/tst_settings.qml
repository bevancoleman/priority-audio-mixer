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


    function test_a_running_daemon_can_be_stopped_and_not_started() {
        open(Fixtures.status())
        verify(Tree.findText(page, "The daemon (pamd) is running."))
        verify(!Tree.findButton(page, "Start").enabled)
        const stop = Tree.findButton(page, "Stop")
        verify(stop.enabled)
        mouseClick(stop)
        compare(backend.called("stopDaemon").length, 1)
        compare(backend.called("startDaemon").length, 0)
    }

    function test_a_daemon_that_is_not_running_can_be_started_and_not_stopped() {
        open(Fixtures.status(), { connected: false })
        verify(Tree.findText(page, "The daemon (pamd) is not running."))
        verify(!Tree.findButton(page, "Stop").enabled)
        const start = Tree.findButton(page, "Start")
        verify(start.enabled)
        mouseClick(start)
        compare(backend.called("startDaemon").length, 1)
        compare(backend.called("stopDaemon").length, 0)
    }

    function test_why_a_start_or_stop_failed_is_shown_under_the_buttons() {
        open(Fixtures.status(), { connected: false, serviceError: "Could not start the daemon: the pamd.service service is not installed." })
        compare(Tree.findText(page, "Could not start the daemon: the pamd.service service is not installed."), null)
        mouseClick(Tree.findButton(page, "Start"))
        verify(Tree.findText(page, "Could not start the daemon: the pamd.service service is not installed."))
    }

    function test_the_service_text_says_closing_the_window_does_not_stop_it() {
        open(Fixtures.status())
        verify(Tree.findText(page, "Stopping it puts every volume and microphone back"))
        verify(Tree.findText(page, "Closing this window does not stop it."))
    }

    function test_a_daemon_that_starts_and_then_stops_is_explained() {
        open(Fixtures.status(), { connected: false, problemAfterStart: "The daemon started and then stopped (it exited with status 1)." })
        page.startCheckMs = 20
        mouseClick(Tree.findButton(page, "Start"))
        compare(Tree.findText(page, "The daemon started and then stopped"), null)
        tryVerify(() => Tree.findText(page, "The daemon started and then stopped (it exited with status 1)."))
    }

    function test_a_daemon_that_did_come_up_is_not_explained_away() {
        open(Fixtures.status(), { connected: false, problemAfterStart: "The daemon started and then stopped." })
        page.startCheckMs = 20
        mouseClick(Tree.findButton(page, "Start"))
        backend.connected = true
        wait(150)
        compare(backend.called("serviceProblem").length, 0)
        compare(Tree.findText(page, "The daemon started and then stopped"), null)
    }
}
