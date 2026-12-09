pragma ComponentBehavior: Bound
import QtQuick

OptionalRow {
    id: phoneRow

    required property Welcome welcome
    readonly property var told: welcome.row("phone")
    readonly property string rowState: told?.state ?? ""

    visible: told !== null && !folded
    lead: Tokens.glyphPhones
    title: "Your phone"
    done: rowState === "done"
    hidden: rowState === "hidden"
    hiddenWords: "Your phone hidden. It stays in Settings."
    sub: done ? told?.detail ?? "Linked."
       : rowState === "busy" ? "Scan the code in Settings with your phone's camera."
       : "Its notifications here, files and the clipboard both ways."
    action: Component {
        Button {
            text: "Link"
            onClicked: phoneRow.welcome.linkPhone()
        }
    }
    onHideAsked: welcome.hideRow("phone")
    onUndone: welcome.unhideRow("phone")
}
