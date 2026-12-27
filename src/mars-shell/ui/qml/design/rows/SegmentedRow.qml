pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var choices
    required property var chosen
    required property var act
    readonly property int stripBesideFrom: 640
    readonly property bool stacked: width < stripBesideFrom

    trail: stacked ? null : besideWords
    below: stacked ? underWords : null

    component Strip: Segmented {
        choices: row.choices
        chosen: row.chosen
        act: row.act
    }
    Component {
        id: besideWords
        Strip {}
    }
    Component {
        id: underWords
        Item {
            implicitHeight: strip.implicitHeight
            Strip {
                id: strip
                width: Math.min(implicitWidth, parent.width)
                height: implicitHeight
            }
        }
    }
}
