pragma ComponentBehavior: Bound
import QtQuick

Txt {
    property bool refused: false

    visible: text !== ""
    role: refused ? "danger" : "caption"
    wrapMode: Text.Wrap
}
