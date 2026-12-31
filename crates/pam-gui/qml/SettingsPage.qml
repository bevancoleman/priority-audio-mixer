import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page

    required property var prefs
    required property var backend
    title: "Settings"
    property int startCheckMs: 4000

    readonly property var ignored: applicationWindow().status && applicationWindow().status.ignored
        ? applicationWindow().status.ignored : []

    Kirigami.FormLayout {
        ColumnLayout {
            Kirigami.FormData.label: "Background service:"
            Kirigami.FormData.labelAlignment: Qt.AlignTop
            spacing: Kirigami.Units.smallSpacing
            id: service
            property string error: ""
            // Starting only queues the start. A daemon that then exits is told here.
            Timer {
                id: startCheck
                interval: page.startCheckMs
                onTriggered: if (!page.backend.connected) service.error = page.backend.serviceProblem()
            }
            QQC2.Label {
                text: page.backend.connected ? "The daemon (pamd) is running." : "The daemon (pamd) is not running."
                font.bold: true
            }
            RowLayout {
                QQC2.Button {
                    text: "Start"
                    icon.name: "media-playback-start"
                    enabled: !page.backend.connected
                    onClicked: {
                        service.error = page.backend.startDaemon()
                        if (service.error === "") startCheck.restart()
                    }
                }
                QQC2.Button {
                    text: "Stop"
                    icon.name: "media-playback-stop"
                    enabled: page.backend.connected
                    onClicked: service.error = page.backend.stopDaemon()
                }
            }
            QQC2.Label {
                visible: service.error !== ""
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.negativeTextColor
                text: service.error
            }
            QQC2.Label {
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.disabledTextColor
                text: "The daemon does the ducking and routes the microphone, and runs as a systemd user service. Stopping it puts every volume and microphone back, and nothing is ducked until you start it again. Closing this window does not stop it."
            }
        }
        QQC2.Button {
            Kirigami.FormData.label: "First-time setup:"
            text: "Run the setup again"
            icon.name: "tools-wizard"
            onClicked: applicationWindow().showSetup()
        }
        QQC2.Switch {
            Kirigami.FormData.label: "Closing the window:"
            text: "Keep running in the tray"
            checked: page.prefs.closeToTray
            onToggled: page.prefs.closeToTray = checked
        }
        QQC2.Label {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.disabledTextColor
            text: "On: closing the window hides it, and the tray icon brings it back or quits. Off: closing the window quits it. Either way the daemon (pamd) keeps ducking."
        }
        QQC2.Switch {
            Kirigami.FormData.label: "Behind the scenes:"
            text: "Show the activity log"
            checked: page.prefs.showLog
            onToggled: page.prefs.showLog = checked
        }
        QQC2.Label {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            wrapMode: Text.WordWrap
            color: Kirigami.Theme.disabledTextColor
            text: "Adds a Log page to the sidebar that lists what the daemon detects and decides, such as who started speaking and what was ducked. Handy when something does not do what you expect."
        }
        ColumnLayout {
            Kirigami.FormData.label: "Ignored programs:"
            Kirigami.FormData.labelAlignment: Qt.AlignTop
            spacing: Kirigami.Units.smallSpacing
            QQC2.Label {
                visible: page.ignored.length === 0
                Layout.maximumWidth: Kirigami.Units.gridUnit * 24
                wrapMode: Text.WordWrap
                color: Kirigami.Theme.disabledTextColor
                text: "None. Use Ignore on a program under “Other apps playing sound” on the Mixer page to stop it being listed, for example text-to-speech."
            }
            Repeater {
                model: page.ignored
                delegate: RowLayout {
                    required property string modelData
                    QQC2.Label { text: modelData; Layout.minimumWidth: Kirigami.Units.gridUnit * 12 }
                    QQC2.Button {
                        text: "List again"
                        icon.name: "edit-undo"
                        onClicked: page.backend.ignoreProgram(modelData, false)
                    }
                }
            }
        }
    }
}
