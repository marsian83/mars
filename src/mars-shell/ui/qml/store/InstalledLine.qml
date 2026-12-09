pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: installedLine

    required property var row
    required property int index
    property string heading
    property Component fold: null
    property string headingAfterFold
    property bool waiting: false
    readonly property var heldVersions: row.held ?? null
    readonly property AppRow appRow: shownRow
    signal aimed(Item source, list<Item> parts, real corner, string id)
    signal picked(Item source, list<Item> parts, real corner, string id)
    signal installAsked(string id)
    signal menuAsked(real x, real y)
    signal reached()

    function versionLine(): string {
        const version = row.version ?? ""
        if (heldVersions !== null)
            return `${heldVersions.undone} came in an update that was undone · ${heldVersions.installed} installed`
        if (waiting)
            return `${version} → ${row.to ?? ""}`
        const size = row.size ?? 0
        return size > 0 ? `${version} · ${Format.bytes(size)}` : version
    }

    Header {
        visible: installedLine.heading !== ""
        first: installedLine.index === 0
        inset: 0
        below: Tokens.storeHeadingBelow
        role: "headline"
        text: installedLine.heading
    }
    Loader {
        width: installedLine.width
        active: installedLine.fold !== null
        sourceComponent: installedLine.fold
    }
    Header {
        visible: installedLine.headingAfterFold !== ""
        above: Tokens.storeSectionGap
        inset: 0
        below: Tokens.storeHeadingBelow
        role: "headline"
        text: installedLine.headingAfterFold
    }
    AppRow {
        id: shownRow
        width: installedLine.width
        row: installedLine.row
        line: installedLine.versionLine()
        pill: installedLine.heldVersions !== null ? "Skipped" : ""
        onActiveFocusChanged: if (activeFocus) installedLine.reached()
        onAimed: (source, parts, corner, id) => installedLine.aimed(source, parts, corner, id)
        onPicked: (source, parts, corner, id) => installedLine.picked(source, parts, corner, id)
        onInstallAsked: id => installedLine.installAsked(id)
        onMenuAsked: (x, y) => installedLine.menuAsked(x, y)
    }
}
