pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: list

    required property AppsFacts facts
    required property ScrollBox box
    readonly property string sought: Format.plain(search.text)
    readonly property bool searching: sought !== ""
    readonly property var apps: searching ? facts.matching(sought) : facts.own
    signal picked(var app)

    function pick(index: int): void {
        const app = apps[index]
        if (!app)
            return
        rows.cursor = index
        picked(app)
    }
    function showAll(): void {
        search.clear()
    }
    function toFirstRow(): void {
        if (apps.length === 0)
            return
        rows.cursor = 0
        rows.forceActiveFocus(Qt.TabFocusReason)
    }

    width: parent ? parent.width : implicitWidth
    onSoughtChanged: rows.cursor = 0

    ListSearch {
        id: search
        objectName: "apps.search"
        width: parent.width
        stepsWhenEmpty: true
        placeholder: "Search your apps"
        onAccepted: if (list.searching) list.pick(0)
        onStepped: step => {
            if (step > 0)
                list.toFirstRow()
        }
    }
    Gap { wide: false }
    SettingsGroup {
        id: card
        visible: list.apps.length > 0
        SettingsRow {
            id: sample
            visible: false
            title: list.facts.roleNames.pdf
            sub: title
            leadSize: Tokens.appRowIcon
        }
        RowsInView {
            id: rows
            objectName: "apps.list"
            box: list.box
            count: list.apps.length
            rowHeight: sample.bodyHeight + seam
            corner: card.radius
            spoken: {
                const app = list.apps[cursor] ?? list.facts.nobody
                return [app.name, list.facts.lineOf(app), list.facts.sizeOf(app)].filter(words => words !== "").join(", ")
            }
            onActivated: index => list.pick(index)
            onLeftAtTop: search.focusField()
            delegate: SettingsRow {
                id: row
                required property int index
                readonly property int at: rows.indexIn(index)
                readonly property var app: list.apps[at] ?? list.facts.nobody
                y: rows.topAt(at)
                visible: at >= 0
                groupItem: rows
                takesKeys: false
                first: at === 0
                last: at === rows.count - 1
                objectName: "apps.app." + app.id
                title: app.name
                sub: list.facts.lineOf(app)
                iconNames: [app.icon ?? ""]
                lead: Tokens.glyphApps
                leadSize: Tokens.appRowIcon
                leadTall: sample.bodyHeight - 2 * leadRoom
                value: list.facts.sizeOf(app)
                valueNum: true
                chevron: true
                clickable: true
                onClicked: list.pick(at)
            }
        }
    }
    EmptyState {
        visible: list.facts.known && list.apps.length === 0
        text: list.searching ? `No app called “${search.text.trim()}”` : "No apps yet. The ones you install show up here."
    }
}
