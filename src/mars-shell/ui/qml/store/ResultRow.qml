pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: result

    required property var entry
    required property int index
    property string heading
    property bool selected: false
    readonly property Item row: appRow
    signal aimed(Item source, list<Item> parts, real corner, string id)
    signal picked(Item source, list<Item> parts, real corner, string id)
    signal installAsked(string id)
    signal reached()

    Header {
        visible: result.heading !== ""
        above: Tokens.storeSectionGap
        inset: 0
        below: Tokens.storeHeadingBelow
        role: "headline"
        text: result.heading
    }
    AppRow {
        id: appRow
        width: result.width
        row: result.entry
        kicker: result.entry.vaur_match === true ? "VAUR version match" : ""
        selected: result.selected
        onActiveFocusChanged: if (activeFocus) result.reached()
        onAimed: (source, parts, corner, id) => result.aimed(source, parts, corner, id)
        onPicked: (source, parts, corner, id) => result.picked(source, parts, corner, id)
        onInstallAsked: id => result.installAsked(id)
    }
}
