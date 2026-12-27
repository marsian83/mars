pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: picker

    property string chosen
    property string emptyText: "No apps"
    property string failure
    property var catalog: []
    property bool fetched: false
    property int loads: 0
    property int cursor: -1
    readonly property string query: search.text.trim().toLowerCase()
    readonly property var offered: catalog.filter(app => picker.matches(app))
    signal picked(var app)

    onOfferedChanged: cursor = -1
    function step(by: int): void {
        cursor = Math.max(0, Math.min(offered.length - 1, cursor + by))
        offeredList.reveal(cursor)
    }

    function matches(app: var): bool {
        return query === "" || app.name.toLowerCase().includes(query) || app.id.toLowerCase().includes(query)
    }
    function load(verb: string): void {
        search.clear()
        failure = ""
        fetched = false
        catalog = []
        const asked = ++loads
        Core.call(verb, {}, (ok, reply) => picker.loaded(asked, ok, reply))
    }
    function loaded(asked: int, ok: bool, reply: var): void {
        if (asked !== loads)
            return
        fetched = true
        if (ok)
            catalog = reply.apps ?? []
        else
            failure = Format.failure(reply)
    }

    implicitWidth: column.implicitWidth
    implicitHeight: column.implicitHeight

    Column {
        id: column
        width: picker.width
        spacing: Tokens.fieldGap
        Field {
            id: search
            width: parent.width
            focus: true
            kind: "search"
            placeholder: "Search apps"
            onAccepted: {
                if (picker.offered.length > 0)
                    picker.picked(picker.offered[Math.max(0, picker.cursor)])
            }
            onKeyPressed: event => {
                const by = event.key === Qt.Key_Down ? 1 : event.key === Qt.Key_Up ? -1 : 0
                if (by === 0 || picker.offered.length === 0)
                    return
                event.accepted = true
                picker.step(by)
            }
        }
        ScrollList {
            id: offeredList
            width: parent.width
            height: Tokens.pickListHeight
            model: picker.offered
            delegate: PickRow {
                id: appRow
                required property var modelData
                required property int index
                Accessible.name: appRow.modelData.name
                held: appRow.index === picker.cursor
                width: offeredList.width - offeredList.indicatorRoom
                selected: appRow.modelData.id === picker.chosen
                lead: appRow.modelData.icon ? ({ icons: [appRow.modelData.icon] }) : ({ glyph: Tokens.glyphApps })
                title: appRow.modelData.name
                onClicked: picker.picked(appRow.modelData)
            }
        }
        Txt {
            width: parent.width
            visible: (picker.fetched && picker.offered.length === 0) || picker.failure !== ""
            role: "meta"
            wrapMode: Text.Wrap
            text: picker.failure !== "" ? picker.failure : picker.catalog.length === 0 ? picker.emptyText : "No apps match"
        }
    }
}
