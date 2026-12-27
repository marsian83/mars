pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var sender
    required property int most
    required property Menu menu
    required property SenderChoices choices
    readonly property string until: choices.untilWords(sender)

    objectName: "notifications.app." + (sender.id ?? "")
    iconNames: [sender.icon ?? ""]
    lead: Tokens.glyphBell
    title: sender.name ?? ""
    sub: until !== "" ? `Until ${until}` : ""
    subNum: true
    trail: Component {
        Row {
            CountBar {
                anchors.verticalCenter: parent.verticalCenter
                count: row.sender.count ?? 0
                most: row.most
                quiet: row.choices.levelOf(row.sender) !== "show"
                Accessible.role: Accessible.StaticText
                Accessible.name: `${Format.number(count)} this week`
            }
            PickButton {
                objectName: row.objectName + ".pick"
                width: Tokens.pickColumn
                name: row.title
                text: row.choices.levelName(row.sender)
                onOpened: offer(row.menu, row.choices.menuFor(row.sender))
            }
        }
    }
}
