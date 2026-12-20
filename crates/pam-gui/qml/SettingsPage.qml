import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page

    required property var prefs
    title: "Settings"

    Kirigami.FormLayout {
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
            text: "Adds a Log page to the menu that lists what the daemon detects and decides, such as who started speaking and what was ducked. Handy when something does not do what you expect."
        }
    }
}
