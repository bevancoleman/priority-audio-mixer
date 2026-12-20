import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// What the daemon has been doing, for when you want to see behind the scenes. It only exists
// while "Show the activity log" is on in Settings.
Kirigami.Page {
    id: page

    required property var backend
    title: "Activity log"

    readonly property var lines: backend.logJson.length > 0 ? JSON.parse(backend.logJson) : []
    readonly property var levels: [
        { text: "Errors only", rank: 0 },
        { text: "Warnings and errors", rank: 1 },
        { text: "Everything the daemon says", rank: 2 },
        { text: "Include debug", rank: 3 }
    ]
    readonly property var rankOf: ({ ERROR: 0, WARN: 1, INFO: 2, DEBUG: 3, TRACE: 4 })
    property bool following: true

    readonly property var shown: {
        const limit = levels[levelBox.currentIndex].rank
        const needle = search.text.trim().toLowerCase()
        return lines.filter(l => rankOf[l.level] <= limit
                                 && (needle === "" || l.text.toLowerCase().includes(needle)))
    }

    function format(line) {
        const time = new Date(line.time_ms).toLocaleTimeString(Qt.locale(), "HH:mm:ss")
        return time + "  " + line.level.padEnd(5) + "  " + line.text
    }

    Component.onCompleted: backend.watchLog(true)
    Component.onDestruction: backend.watchLog(false)

    // Only here to put text on the clipboard.
    TextEdit { id: clipboard; visible: false }

    FileDialog {
        id: saveDialog
        fileMode: FileDialog.SaveFile
        nameFilters: ["Text files (*.txt)"]
        currentFile: "file:///" + "priority-audio-mixer-log.txt"
        onAccepted: {
            const ok = page.backend.saveFile(selectedFile.toString().replace("file://", ""),
                                             page.shown.map(page.format).join("\n") + "\n")
            applicationWindow().showPassiveNotification(ok ? "Log saved" : "Could not save the log")
        }
    }

    header: QQC2.ToolBar {
        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing
            QQC2.ComboBox {
                id: levelBox
                model: page.levels
                textRole: "text"
                currentIndex: 2
                implicitWidth: Kirigami.Units.gridUnit * 14
            }
            Kirigami.SearchField {
                id: search
                Layout.fillWidth: true
                placeholderText: "Search the log"
            }
            QQC2.ToolButton {
                icon.name: "go-bottom"
                checkable: true
                checked: page.following
                onToggled: page.following = checked
                text: "Follow"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.text: "Keep the newest line in view"
            }
            QQC2.ToolButton {
                icon.name: "edit-copy"
                text: "Copy"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.text: "Copy the lines shown"
                onClicked: {
                    clipboard.text = page.shown.map(page.format).join("\n")
                    clipboard.selectAll()
                    clipboard.copy()
                    applicationWindow().showPassiveNotification("Copied " + page.shown.length + " lines")
                }
            }
            QQC2.ToolButton {
                icon.name: "document-save"
                text: "Save"
                display: QQC2.AbstractButton.IconOnly
                QQC2.ToolTip.visible: hovered
                QQC2.ToolTip.text: "Save the lines shown to a file"
                onClicked: saveDialog.open()
            }
        }
    }

    ListView {
        id: list
        anchors.fill: parent
        clip: true
        model: page.shown
        boundsBehavior: Flickable.StopAtBounds
        onModelChanged: if (page.following) Qt.callLater(positionViewAtEnd)
        // Scrolling up by hand stops following, so the page does not fight the reader.
        onMovingChanged: if (moving && !atYEnd) page.following = false

        delegate: QQC2.Label {
            required property var modelData
            width: ListView.view.width
            text: page.format(modelData)
            font.family: "monospace"
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            color: modelData.level === "ERROR" ? Kirigami.Theme.negativeTextColor
                 : modelData.level === "WARN" ? Kirigami.Theme.neutralTextColor
                 : modelData.level === "DEBUG" ? Kirigami.Theme.disabledTextColor
                 : Kirigami.Theme.textColor
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: list.count === 0
            text: page.backend.connected
                ? (page.lines.length === 0 ? "Nothing has been logged yet" : "No lines match")
                : "The daemon is not running"
            explanation: page.backend.connected && page.lines.length === 0
                ? "Lines appear here as the daemon detects speech, ducks and restores audio." : ""
        }
    }
}
