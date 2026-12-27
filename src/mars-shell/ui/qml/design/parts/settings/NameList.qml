pragma ComponentBehavior: Bound
import QtQuick

Txt {
    required property list<string> names
    readonly property real spread: 1.5

    leftPadding: Tokens.pad
    rightPadding: Tokens.pad
    bottomPadding: Tokens.pad
    role: "sub"
    wrapMode: Text.Wrap
    lineHeight: spread
    text: names.join("\n")
}
