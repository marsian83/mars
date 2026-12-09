pragma ComponentBehavior: Bound
import QtQuick

OptionalRow {
    id: secureBootRow

    required property Welcome welcome
    required property bool watching
    required property Menu menu
    readonly property var told: welcome.row("secureboot")
    readonly property string rowState: told?.state ?? ""

    readonly property Topic bootTopic: Topic {
        name: secureBootRow.told !== null && secureBootRow.watching && !secureBootRow.hidden ? "secureboot" : ""
    }
    readonly property SecureBootState secureBoot: SecureBootState {
        told: secureBootRow.bootTopic.data
        menu: secureBootRow.menu
    }

    visible: told !== null && !folded
    lead: Tokens.glyphSecureBoot
    title: "Secure Boot"
    done: rowState === "done"
    hidden: rowState === "hidden"
    hiddenWords: "Secure Boot hidden. It stays in Settings."
    sub: secureBoot.words
    subTone: secureBoot.troubled ? "danger" : ""
    busy: secureBoot.enrolling
    below: secureBoot.below
    action: secureBoot.trail
    onHideAsked: welcome.hideRow("secureboot")
    onUndone: welcome.unhideRow("secureboot")
}
