pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property SettingsPage page
    required property RowAccordion accordion
    required property string key
    required property string verb
    required property string placeholder
    required property string chosen
    required property var rowsIn
    required property var changeFor
    property var subOf: found => found.sub ?? ""
    property var captionOf: found => ""
    property string emptyText: "No matches"
    property string credit
    property var found: null
    property string foundFor
    property bool opening: false
    property string failure
    signal applied(var reply)

    clickable: true
    busy: change.running || (expanded && found === null)
    expanded: accordion.opened === key
    onClicked: accordion.toggle(row, key)
    onExpandedChanged: {
        if (!expanded)
            return
        opening = true
        look("");
        (detailItem as FoundList)?.startOver()
    }

    function look(query: string): void {
        finder.ask(query, (ok, reply) => {
            if (!ok && reply.code === "superseded")
                return
            row.failure = ok ? "" : Format.failure(reply)
            row.found = ok ? row.rowsIn(reply, query) : []
            row.foundFor = query
            if (row.opening)
                Qt.callLater(row.accordion.showOpened)
            row.opening = false
        })
    }
    function choose(picked: var, byKey: bool): void {
        if (change.running)
            return
        if (picked.id === chosen) {
            fold(byKey)
            return
        }
        change.run(picked.id, landed => page.run("region.set", changeFor(picked), (ok, reply) => {
            landed(ok, reply)
            if (!ok)
                return
            row.fold(byKey)
            row.applied(reply)
        }))
    }
    function fold(byKey: bool): void {
        if (!expanded)
            return
        accordion.toggle(row, key)
        if (byKey)
            nextItemInFocusChain().forceActiveFocus(Qt.TabFocusReason)
    }

    InFlight { id: change }
    NewestCall {
        id: finder
        act: (query, done) => Core.call(row.verb, { query: query }, done)
    }

    detail: Component {
        FoundList {
            placeholder: row.placeholder
            emptyText: row.emptyText
            credit: row.credit
            rows: row.found
            rowsFor: row.foundFor
            chosen: row.chosen
            failure: row.failure
            subOf: row.subOf
            captionOf: row.captionOf
            onQueryChanged: row.look(query)
            onPicked: (picked, byKey) => row.choose(picked, byKey)
            onDismissed: row.fold(true)
        }
    }
}
