pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: searchPage

    required property string query
    required property bool vaur
    required property var nextGeneration
    signal aimed(Item source, list<Item> parts, real corner, string id)
    signal picked(Item source, list<Item> parts, real corner, string id)
    signal installAsked(string id)
    signal removeAsked(string id)
    signal shotPicked(string name, var shots, int index)

    property int sentGen: 0
    property var answer: null
    property string queryError
    readonly property bool answered: answer?.gen === sentGen
    readonly property string problem: queryError || (answered ? answer?.vaur_error ?? "" : "")
    readonly property bool checking: vaur && problem === "" && (!answered || answer?.vaur_pending === true)
    readonly property var apps: answer?.apps ?? []
    readonly property var packages: answer?.packages ?? []
    readonly property bool packagesFirst: answer?.packages_first === true
    property string chosenId: ""
    property int cursor: 0
    readonly property var entries: packagesFirst ? packages.concat(apps) : apps.concat(packages)
    readonly property string paneId: entries.some(entry => entry.id === chosenId) ? chosenId : (entries[0]?.id ?? "")
    readonly property real resultsWidth: Math.max(Tokens.storeResultsLeast, width * Tokens.storeResultsShare)
    readonly property bool paneShown: width - resultsWidth >= Tokens.storePaneLeast
    readonly property real rowsWidth: results.width - 2 * Tokens.storeGap

    function ask(): void {
        if (query === "")
            return
        const gen = nextGeneration()
        sentGen = gen
        queryError = ""
        Core.call("store.query", { gen: gen, text: query, vaur: vaur }, (ok, reply) => {
            if (ok || gen !== searchPage?.sentGen)
                return
            searchPage.answer = null
            searchPage.queryError = Format.failure(reply)
        })
    }
    function take(): void {
        const latest = resultsTopic.data
        if (latest.gen !== sentGen || latest.text !== query)
            return
        if ((latest.vaur === true) !== vaur) {
            answer = null
            queryError = "The Store did not apply the search filter. Restart the Store and try again."
            return
        }
        queryError = ""
        const fresh = !answered
        answer = latest
        if (!fresh)
            return
        cursor = 0
        results.toTop()
    }
    function choose(source: Item, parts: list<Item>, corner: real, id: string): void {
        if (!paneShown) {
            picked(source, parts, corner, id)
            return
        }
        pane.show(id, true)
        chosenId = id
    }
    function headingAt(index: int): string {
        if (!packagesFirst)
            return index === apps.length && packages.length > 0 ? "Other packages" : ""
        if (index === 0)
            return "Packages"
        return index === packages.length ? "Apps" : ""
    }
    function moveCursor(to: int): void {
        if (entries.length === 0)
            return
        cursor = Math.max(0, Math.min(entries.length - 1, to))
        results.reveal(cursor)
        const result = results.itemAt(cursor) as ResultRow
        result?.row.forceActiveFocus()
    }

    onQueryChanged: if (sentGen !== 0) ask()
    onVaurChanged: {
        answer = null
        chosenId = ""
        if (sentGen !== 0)
            ask()
    }
    onPaneIdChanged: pane.show(paneId, false)
    Component.onCompleted: ask()

    Keys.onPressed: event => {
        const step = ListKeys.step(event)
        if (step === 0 || searchPage.entries.length === 0)
            return
        if (event.key === Qt.Key_Backtab && searchPage.cursor === 0 && searchPage.problem !== "")
            return
        event.accepted = true
        searchPage.moveCursor(searchPage.cursor + step)
    }

    Topic {
        id: resultsTopic
        name: "store.results"
        onChanged: searchPage.take()
    }
    Pending { id: checkingVersions; active: searchPage.checking }

    ScrollList {
        id: results
        width: searchPage.paneShown ? searchPage.resultsWidth : searchPage.width
        height: searchPage.height
        model: searchPage.entries.length
        indent: Tokens.storeGap
        header: Column {
            width: searchPage.rowsWidth
            topPadding: Tokens.storePageTop
            bottomPadding: Tokens.gap

            Txt {
                width: parent.width
                role: "headline"
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                maximumLineCount: 2
                elide: Text.ElideRight
                text: `Search results for “${searchPage.query}”`
            }
            Txt {
                width: parent.width
                visible: searchPage.problem !== ""
                topPadding: Tokens.gap
                role: "danger"
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                text: searchPage.problem
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
            Button {
                visible: searchPage.problem !== ""
                kind: "link"
                text: "Try again"
                onActiveFocusChanged: if (activeFocus) results.toTop()
                onClicked: searchPage.ask()
            }
            Row {
                id: checkingLine
                width: parent.width
                visible: checkingVersions.shown
                topPadding: Tokens.gap
                spacing: Tokens.controlGap
                Spinner {
                    id: checkingSpinner
                    anchors.verticalCenter: checkingLabel.verticalCenter
                    spinning: checkingVersions.shown
                }
                Txt {
                    id: checkingLabel
                    width: Math.max(0, checkingLine.width - checkingSpinner.width - checkingLine.spacing)
                    role: "sub"
                    wrapMode: Text.Wrap
                    text: "Checking AUR versions with VAUR…"
                    Accessible.role: Accessible.StaticText
                    Accessible.name: text
                }
            }
            Txt {
                width: parent.width
                visible: searchPage.answered && !searchPage.checking && searchPage.problem === "" && searchPage.entries.length === 0
                topPadding: Tokens.storeEmptyPad
                bottomPadding: Tokens.storeEmptyPad
                role: "empty"
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                text: searchPage.vaur ? `No results for “${searchPage.query}” with the VAUR filter on. Try a different name.`
                                      : `Nothing called “${searchPage.query}”. Check the spelling, or try what the app does.`
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
        }
        footer: Item { height: Tokens.storePageBottom }
        delegate: ResultRow {
            id: result
            width: searchPage.rowsWidth
            entry: searchPage.entries[result.index] ?? { id: "", name: "" }
            heading: searchPage.headingAt(result.index)
            selected: searchPage.paneShown && result.entry.id === searchPage.paneId
            onReached: searchPage.cursor = result.index
            onAimed: (source, parts, corner, id) => {
                if (!searchPage.paneShown)
                    searchPage.aimed(source, parts, corner, id)
            }
            onPicked: (source, parts, corner, id) => searchPage.choose(source, parts, corner, id)
            onInstallAsked: id => searchPage.installAsked(id)
        }
    }

    Hairline {
        vertical: true
        visible: searchPage.paneShown
        x: searchPage.resultsWidth
        height: searchPage.height
    }

    SearchPane {
        id: pane
        visible: searchPage.paneShown
        x: searchPage.resultsWidth + 1
        width: searchPage.width - x
        height: searchPage.height
        onInstallAsked: id => searchPage.installAsked(id)
        onRemoveAsked: id => searchPage.removeAsked(id)
        onShotPicked: (name, shots, index) => searchPage.shotPicked(name, shots, index)
    }
}
