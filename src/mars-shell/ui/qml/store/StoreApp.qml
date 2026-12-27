pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: app
    name: "store"
    title: "Store"
    implicitWidth: Tokens.storeWidth
    implicitHeight: Tokens.storeHeight
    shown: true
    onClosed: Qt.quit()

    property string place: "today"
    property bool vaur: false
    property int searchGeneration: 0
    readonly property string query: side.query
    readonly property var categories: categoriesTopic.data.items ?? []
    readonly property var shownCategory: categories.find(category => `category:${category.id}` === place) ?? null
    readonly property bool online: storeTopic.data.online !== false
    property string openedId
    property url openedIcon
    property string openedGlyph
    property string openedName
    property real pageOpens: 0
    readonly property string appPagePrefix: "app:"
    property string pageSession: ""
    property var firmwareResult: null

    onQueryChanged: {
        expand.leave()
        if (vaur && query === "")
            Core.send("store.query", { gen: 0, text: "" })
    }
    onVaurChanged: if (query !== "") expand.leave()

    function go(chosen: string): void {
        const samePage = chosen === place && query === ""
        shotViewer.close()
        side.clearSearch()
        place = chosen
        if (samePage)
            expand.stepBack()
        else
            expand.leave()
        pages.forceActiveFocus()
    }
    function aim(source: Item, parts: list<Item>, corner: real, id: string): void {
        if (expand.shown && !expand.leaving)
            return
        const picture = parts[0] as AppIcon
        openedId = id
        openedIcon = picture?.source ?? ""
        openedGlyph = picture?.glyph ?? ""
        openedName = (parts[1] as Text)?.text ?? ""
        expand.prepare(source, parts, corner)
    }
    function pick(source: Item, parts: list<Item>, corner: real, id: string): void {
        aim(source, parts, corner, id)
        expand.open()
        expand.forceActiveFocus()
    }
    function openApp(id: string): void {
        shotViewer.close()
        side.clearSearch()
        openedId = id
        openedIcon = ""
        openedGlyph = ""
        openedName = ""
        if (expand.shown && !expand.leaving) {
            expand.toTop()
            expand.open()
            return
        }
        expand.prepare(null, [], 0)
        expand.open()
        expand.forceActiveFocus()
    }
    function stepIntoPage(): void {
        pages.forceActiveFocus()
        const pairList = pages.item as AppPairList
        const installed = pages.item as InstalledPage
        const search = pages.item as SearchPage
        pairList?.moveCursor(0)
        installed?.moveCursor(0)
        if (search)
            search.moveCursor(search.cursor)
    }
    function noteFirmwareResult(): void {
        const result = installedTopic.data.firmware?.last_result ?? null
        if (seen.firmwareResultAt === 0) {
            seen.firmwareResultAt = Math.max(result?.at ?? 0, Math.floor(Date.now() / 1000))
            return
        }
        if (result === null || result.at <= seen.firmwareResultAt)
            return
        firmwareResult = result
    }
    function planAsked(kind: string, id: string): void {
        planFlow.ask(kind, id)
    }
    function stepBack(): bool {
        if (expand.stepBack())
            return true
        if (query !== "") {
            side.clearSearch()
            pages.forceActiveFocus()
            return true
        }
        if (place === "recent") {
            go("today")
            return true
        }
        if (pages.activeFocus)
            return false
        pages.forceActiveFocus()
        return true
    }
    function placeName(): string {
        if (query !== "")
            return "Results"
        if (place === "installed")
            return "Installed"
        if (place === "recent")
            return "Recently updated"
        if (place === "extensions")
            return "Extensions"
        return shownCategory?.name ?? "Today"
    }
    function shownPage(): Component {
        if (query !== "")
            return searchPage
        if (place === "installed")
            return installedPage
        if (place === "recent")
            return recentPage
        if (place === "extensions")
            return extensionsPage
        if (shownCategory !== null)
            return categoryPage
        return todayPage
    }

    onOnlineChanged: if (online) StoreShots.fetchUnreached()
    Timer {
        running: app.online && StoreShots.unreached
        repeat: true
        interval: 60000
        onTriggered: StoreShots.fetchUnreached()
    }
    Topic { id: storeTopic; name: "store" }
    Topic { id: categoriesTopic; name: "store.categories" }
    Topic {
        id: installedTopic
        name: "store.installed"
        onChanged: app.noteFirmwareResult()
    }
    StoreSeen { id: seen }
    Topic {
        name: "store.page"
        onChanged: {
            const opens = data.opens ?? 0
            if (opens === app.pageOpens && Core.session === app.pageSession)
                return
            app.pageOpens = opens
            app.pageSession = Core.session
            const page = data.page ?? ""
            if (page === "")
                return
            Core.call("store.page_taken", { opens: opens }, Core.logged("store: take the page asked for"))
            if (side.fixedPlaces.some(entry => entry.place === page))
                app.go(page)
            else if (page.startsWith(app.appPagePrefix))
                app.openApp(page.slice(app.appPagePrefix.length))
        }
    }
    Topic {
        name: "store.events"
        onEvent: name => {
            if (name === "store.raise")
                app.raise()
            else if (name === "store.close")
                Qt.quit()
        }
    }

    PlanFlow {
        id: planFlow
        seeing: app.active
        vaur: app.vaur
    }

    Shortcut { sequence: "Ctrl+1"; onActivated: app.go("today") }
    Shortcut { sequence: "Ctrl+2"; onActivated: app.go("installed") }
    Shortcut { sequence: "Ctrl+3"; onActivated: app.go("extensions") }

    Component {
        id: todayPage
        TodayPage {
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onRecentAsked: app.go("recent")
            onInstallAsked: id => app.planAsked("install", id)
        }
    }

    Component {
        id: recentPage
        RecentPage {
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onInstallAsked: id => app.planAsked("install", id)
        }
    }

    Component {
        id: installedPage
        InstalledPage {
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onUpdateAllAsked: app.planAsked("update_all", "")
            onRemoveAsked: id => app.planAsked("remove", id)
            onInstallAnywayAsked: id => app.planAsked("install_anyway", id)
            firmwareResult: app.firmwareResult
            onFirmwareResultShown: at => seen.firmwareResultAt = Math.max(seen.firmwareResultAt, at)
            onFirmwareResultAnswered: app.firmwareResult = null
        }
    }

    Component {
        id: extensionsPage
        StoreExtensionsPage {
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onInstallAsked: id => app.planAsked("install", id)
        }
    }

    Component {
        id: categoryPage
        CategoryPage {
            category: app.shownCategory
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onInstallAsked: id => app.planAsked("install", id)
        }
    }

    Component {
        id: searchPage
        SearchPage {
            query: app.query
            vaur: app.vaur
            nextGeneration: () => ++app.searchGeneration
            onAimed: (source, parts, corner, id) => app.aim(source, parts, corner, id)
            onPicked: (source, parts, corner, id) => app.pick(source, parts, corner, id)
            onInstallAsked: id => app.planAsked("install", id)
            onRemoveAsked: id => app.planAsked("remove", id)
            onShotPicked: (name, shots, index) => shotViewer.openAt(name, shots, index)
        }
    }

    FocusScope {
        id: body
        width: app.width
        height: app.height
        focus: true
        Keys.onEscapePressed: event => event.accepted = app.stepBack()
        Keys.onPressed: event => {
            const letter = ListKeys.typedLetter(event)
            if (letter === "")
                return
            event.accepted = true
            side.typeIntoSearch(letter)
        }

        StoreSide {
            id: side
            width: Tokens.storeSide
            height: parent.height
            current: app.place
            vaur: app.vaur
            onVaurToggled: on => app.vaur = on
            categories: app.categories
            updatesWaiting: (installedTopic.data.updates?.count ?? 0) + (installedTopic.data.firmware?.count ?? 0)
            onPicked: chosen => app.go(chosen)
            onStepAsked: app.stepIntoPage()
        }

        Item {
            x: side.width
            width: parent.width - x
            height: parent.height
            Grow {
                id: catalogSpace
                width: parent.width
                open: catalogStatus.visible
                Item {
                    width: catalogSpace.width
                    height: Tokens.storePageTop + catalogStatus.implicitHeight
                    CatalogStatus {
                        id: catalogStatus
                        y: Tokens.storePageTop
                        width: parent.width
                        inset: Tokens.storePageX
                        store: storeTopic
                    }
                }
            }
            Loader {
                id: pages
                y: catalogSpace.height
                width: parent.width
                height: parent.height - y
                focus: true
                sourceComponent: app.shownPage()
            }
            Expand {
                id: expand
                y: pages.y
                width: parent.width
                height: pages.height
                behind: pages
                onClosed: pages.forceActiveFocus()
                page: Component {
                    AppPage {
                        appId: app.openedId
                        startIcon: app.openedIcon
                        startGlyph: app.openedGlyph
                        startName: app.openedName
                        backText: app.placeName()
                        rested: expand.shown && !expand.moving && expand.at >= 1
                        onBackAsked: expand.stepBack()
                        onInstallAsked: id => app.planAsked("install", id)
                        onRemoveAsked: id => app.planAsked("remove", id)
                        onShotPicked: (name, shots, index) => shotViewer.openAt(name, shots, index)
                    }
                }
            }
        }
    }

    ShotViewer {
        id: shotViewer
        covered: body
    }
}
