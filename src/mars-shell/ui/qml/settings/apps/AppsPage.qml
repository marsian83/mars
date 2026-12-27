pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property list<string> mainRows: ["Default apps", "Open at login", "Came with other apps"]
    readonly property list<string> browserRows: ["Colours", "Follow theme", "Translucent", "Websites"]
    readonly property var iconColors: [{ key: "original", name: "Original" }, { key: "tinted", name: "Tinted" }]
    readonly property HeldPick iconColor: HeldPick { inEffect: appsTopic.data.icon_color ?? "original" }
    property string openedId
    property string waitingApp
    property string waitingRow
    readonly property bool waiting: waitingApp !== "" || waitingRow !== ""
    property bool rowIsInApp: false

    function openPage(name: string): void {
        stopWaiting()
        enter(name)
    }
    function openApp(id: string): void {
        openedId = id
        openPage("app")
    }
    function showApp(id: string, rowTitle: string): void {
        waitingApp = id
        waitingRow = rowTitle
        if (facts.appWith(id) === null)
            showMain()
        showWaiting()
    }
    function subpageWith(rowTitle: string): SettingsSubpage {
        if (rowIsInApp)
            return appPage
        if (mainRows.includes(rowTitle))
            return null
        if (browserRows.includes(rowTitle))
            return browserPage(rowTitle)
        return [defaultsPage, loginPage].find(subpage => page.itemTitled(subpage.column, rowTitle) !== null) ?? null
    }
    function browserPage(rowTitle: string): SettingsSubpage {
        const browsers = facts.themedBrowsers()
        if (browsers.length === 0) {
            waitingRow = rowTitle
            return null
        }
        openedId = (browsers.find(browser => browser.themed_browser === "zen-browser") ?? browsers[0]).id
        return appPage
    }
    function showWaiting(): void {
        const id = waitingApp
        const rowTitle = waitingRow
        if (!waiting || id !== "" && facts.appWith(id) === null)
            return
        stopWaiting()
        if (id === "") {
            reveal(rowTitle)
            return
        }
        openApp(id)
        rowIsInApp = true
        reveal(rowTitle)
        rowIsInApp = false
    }
    function stopWaiting(): void {
        waitingApp = ""
        waitingRow = ""
    }

    function startAgain(): void {
        stopWaiting()
        list.showAll()
    }

    onVisibleChanged: if (!visible) startAgain()
    onWantedRowChanged: if (wantedRow !== "") list.showAll()

    AppsFacts {
        id: facts
        followed: page.seen
        onInstalledChanged: {
            if (appPage.visible && facts.appWith(page.openedId) === null)
                page.stepBack()
            if (page.waiting)
                Qt.callLater(page.showWaiting)
        }
    }
    Timer {
        interval: page.revealWaitMs
        running: page.waiting && facts.known
        onTriggered: page.stopWaiting()
    }
    Topic { id: appsTopic; name: "apps" }
    AppsChanges { id: changes; host: page; facts: facts }
    RowAccordion { id: accordion; box: page.scroller }
    aside: [
        Menu { id: menu },
        AppRemoval {
            id: removal
            menu: menu
            facts: facts
            app: appPage.app
            shown: appPage.visible
            onStarted: page.showFailure("", "")
            onFailed: problem => page.showFailure("apps.remove", problem)
        },
        SolidWindows {
            id: solid
            app: appPage.app
            ownWindow: facts.isOwn(appPage.app)
            followed: appPage.followed && !appPage.app.terminal
        }
    ]

    PageNote { visible: removal.notice !== ""; text: removal.notice }
    SettingsGroup {
        visible: appsTopic.ready
        SettingsRow {
            title: "Theme apps"
            sub: "Use the theme's colours in other apps"
            trail: Component {
                Switch {
                    checked: !!appsTopic.data.theme_apps
                    act: (on, done) => page.run("apps.theme_apps", { on: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Icon color"
            sub: "Tinted app icons match the theme, downloaded from GitHub"
            trail: Component {
                Segmented {
                    objectName: "settings.apps.icon_color"
                    choices: page.iconColors
                    chosen: page.iconColor.shown
                    onPicked: key => page.iconColor.choose(key, (color, done) => page.run("apps.icon_color", { color: color }, done))
                }
            }
        }
    }
    Gap { visible: appsTopic.ready }
    SettingsGroup {
        SettingsRow {
            objectName: "apps.defaults"
            title: "Default apps"
            sub: "What opens web pages, files and folders"
            chevron: true
            clickable: true
            onClicked: page.openPage(defaultsPage.name)
        }
        SettingsRow {
            objectName: "apps.at_login"
            title: "Open at login"
            value: !facts.loginKnown ? "" : facts.startCount === 0 ? "None" : Format.count(facts.startCount, "app", "apps")
            chevron: true
            clickable: true
            onClicked: page.openPage(loginPage.name)
        }
    }
    Gap {}
    AppList {
        id: list
        facts: facts
        box: page.scroller
        onPicked: app => page.openApp(app.id)
    }
    Gap { visible: others.visible }
    SettingsGroup {
        id: others
        visible: !list.searching && facts.cameWithOthers.length > 0
        CameWithOthers {
            apps: facts.cameWithOthers
            accordion: accordion
        }
    }

    subpages: [
        DefaultAppsPage {
            id: defaultsPage
            facts: facts
            changes: changes
            menu: menu
        },
        LoginPage {
            id: loginPage
            facts: facts
            changes: changes
        },
        OneAppPage {
            id: appPage
            facts: facts
            changes: changes
            removal: removal
            solid: solid
            followed: facts.followed && visible
            appId: page.openedId
        }
    ]
}
