import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page

    required property var backend
    property var status: null
    property var findings: []

    title: "Now"

    // The rows are keyed by app id and only rebuilt when the set or order changes, so a poll
    // that changes a level just updates the existing rows instead of recreating them.
    property var rowIds: []
    onStatusChanged: {
        const ids = Format.orderedApps(status).map(a => a.id)
        if (ids.join("|") !== rowIds.join("|")) rowIds = ids
    }

    // Only warnings and errors interrupt the page; the rest live on the setup page.
    readonly property var problems: findings
        .filter(f => f.severity === "warn" || f.severity === "error")
        .sort((a, b) => (b.severity === "error" ? 1 : 0) - (a.severity === "error" ? 1 : 0))

    actions: [
        Kirigami.Action {
            text: page.status && page.status.paused ? "Resume ducking" : "Pause ducking"
            icon.name: page.status && page.status.paused ? "media-playback-start" : "media-playback-pause"
            enabled: page.status !== null
            onTriggered: page.backend.setPaused(!page.status.paused)
        }
    ]

    header: QQC2.ToolBar {
        visible: page.status !== null
        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            QQC2.Label { text: "Profile" }
            QQC2.ComboBox {
                id: profiles
                model: page.status ? page.status.profiles : []
                textRole: "label"
                currentIndex: page.status ? page.status.profiles.findIndex(p => p.id === page.status.profile) : -1
                onActivated: index => page.backend.setProfile(page.status.profiles[index].id)
            }
            Item { Layout.fillWidth: true }
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.backend.connected
            type: Kirigami.MessageType.Warning
            text: "The Priority Audio Mixer daemon (pamd) is not running. Start it with “systemctl --user start pamd”, or run pamd in a terminal."
        }

        Repeater {
            model: page.problems
            delegate: Kirigami.InlineMessage {
                required property var modelData
                Layout.fillWidth: true
                visible: true
                type: modelData.severity === "error" ? Kirigami.MessageType.Error : Kirigami.MessageType.Warning
                text: modelData.title + ". " + modelData.cause
            }
        }

        Kirigami.Heading {
            visible: page.status !== null
            level: 3
            text: {
                if (!page.status) return ""
                const target = page.status.apps.find(a => a.id === page.status.talk_target)
                return "Your microphone is going to " + (target ? target.label : page.status.talk_target)
            }
        }

        // Rows are sorted by priority, highest first.
        Repeater {
            model: page.rowIds
            delegate: RowLayout {
                id: row
                required property string modelData
                readonly property var app: page.status ? page.status.apps.find(a => a.id === modelData) : undefined
                visible: app !== undefined
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                opacity: (row.app ? row.app.streams : 1) === 0 ? 0.55 : 1

                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 5
                    text: row.app ? Format.roleLabel(row.app, page.status) : ""
                    color: Kirigami.Theme.disabledTextColor
                }
                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 10
                    text: row.app?.label ?? ""
                    font.bold: row.app?.speaking ?? false
                }
                QQC2.ProgressBar {
                    Layout.fillWidth: true
                    from: 0
                    to: 1
                    value: !row.app || row.app.streams === 0 ? 0 : row.app.gain
                }
                QQC2.Label {
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 8
                    text: row.app ? Format.stateText(row.app, page.status.paused) : ""
                    color: row.app?.speaking ? Kirigami.Theme.positiveTextColor
                         : row.app && row.app.gain < 0.995 && row.app.streams > 0 ? Kirigami.Theme.neutralTextColor
                         : Kirigami.Theme.textColor
                }
            }
        }

        Kirigami.Separator { Layout.fillWidth: true; visible: page.status !== null }

        RowLayout {
            Layout.fillWidth: true
            visible: page.status !== null
            QQC2.Label {
                text: "Status: " + Format.summary(page.findings)
                color: Format.worstSeverity(page.findings) === "error" ? Kirigami.Theme.negativeTextColor
                     : Format.worstSeverity(page.findings) === "warn" ? Kirigami.Theme.neutralTextColor
                     : Kirigami.Theme.positiveTextColor
            }
            Item { Layout.fillWidth: true }
            QQC2.Button {
                text: "Run checks again"
                icon.name: "view-refresh"
                onClicked: page.backend.runChecks()
            }
        }
    }
}
