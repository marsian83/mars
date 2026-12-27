pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: senders

    required property var list
    required property bool known
    required property Menu menu
    required property var act
    required property string wanted
    property bool all: false
    readonly property bool wantedIsFolded: list.findIndex(sender => sender.name === wanted) >= shortList
    readonly property int shortList: 5
    readonly property int most: list.reduce((most, sender) => Math.max(most, sender.count), 0)
    readonly property SenderChoices choices: SenderChoices { list: senders.list; act: senders.act }

    width: parent ? parent.width : implicitWidth
    visible: known
    onWantedIsFoldedChanged: if (wantedIsFolded) all = true

    Header { visible: senders.list.length > 0; text: "Notifications this week" }
    Header { visible: senders.list.length === 0; text: "Apps" }
    SettingsGroup {
        Repeater {
            model: senders.all ? senders.list.length : Math.min(senders.list.length, senders.shortList)
            SenderRow {
                required property int index
                sender: senders.list[index] ?? ({})
                most: senders.most
                menu: senders.menu
                choices: senders.choices
            }
        }
        SettingsRow {
            visible: senders.list.length === 0
            title: "No notifications yet"
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            sub: "Apps appear here once they send one"
        }
        SettingsRow {
            objectName: "notifications.all"
            visible: !senders.all && senders.list.length > senders.shortList
            title: `Show All ${Format.number(senders.list.length)} Apps`
            clickable: true
            onClicked: senders.all = true
        }
    }
}
