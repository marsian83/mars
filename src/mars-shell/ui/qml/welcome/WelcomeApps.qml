pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: appsPage

    required property Welcome welcome
    required property bool here
    property var found: ({})
    readonly property bool backendReady: storeTopic.data.backend === "ready"
    readonly property bool catalogReady: storeTopic.data.catalog?.ready === true
    readonly property bool offline: storeTopic.data.online === false
    readonly property bool catalogWanted: here && backendReady && !catalogReady && !offline
    property bool catalogAsked: false
    readonly property var groups: [
        { title: "Need an office suite?", sub: "Documents and spreadsheets.",
          apps: [{ id: "org.libreoffice.LibreOffice", name: "LibreOffice" }, { id: "org.onlyoffice.desktopeditors", name: "ONLYOFFICE Desktop Editors" }] },
        { title: "Need a code editor?", sub: "For code and plain text.",
          apps: [{ id: "com.visualstudio.code", name: "Visual Studio Code" }, { id: "dev.zed.Zed", name: "Zed" }] },
        { title: "Play games?", sub: "Most Windows games run too.",
          apps: [{ id: "com.valvesoftware.Steam", name: "Steam" }, { id: "com.heroicgameslauncher.hgl", name: "Heroic" }] }
    ]
    readonly property var apps: groups.reduce((all, group) => all.concat(group.apps), [])
    readonly property var ids: apps.map(app => app.id)
    readonly property string installingName: {
        const job = flow.job
        if (!flow.followed || flow.jobEnded)
            return ""
        const app = appsPage.apps.find(app => (job.apps ?? []).includes(app.id) && appsPage.found[app.id] !== undefined)
        return app ? appsPage.found[app.id].name : ""
    }

    function keep(id: string, row: var): void {
        const all = Object.assign({}, found)
        all[id] = row
        found = all
    }
    function rowsOf(group: var): var {
        return group.apps.map(app => found[app.id] ?? app).filter(row => row.gone !== true)
    }

    function fetchCatalog(): void {
        if (!catalogWanted || catalogAsked)
            return
        catalogAsked = true
        Core.call("store.catalog", {}, Core.logged("welcome: fetch the Store's catalog"))
    }

    onCatalogWantedChanged: fetchCatalog()

    Topic { id: storeTopic; name: appsPage.here ? "store" : "" }
    Instantiator {
        model: appsPage.here ? appsPage.ids : []
        delegate: Topic {
            required property string modelData
            name: "store.app/" + modelData
            onChanged: if (data.ready === true) appsPage.keep(modelData, data)
        }
    }

    PlanFlow {
        id: flow
        follows: appsPage.here || flow.asked > 0
        seeing: appsPage.here
    }

    Column {
        x: Tokens.welcomeInset
        y: Tokens.welcomeTitleAbove
        width: appsPage.width - 2 * Tokens.welcomeInset
        spacing: Tokens.welcomeActionsAbove

        Column {
            width: parent.width
            spacing: Tokens.welcomeLineAbove
            Txt {
                role: "display"
                text: "Your apps"
            }
            Txt {
                width: Tokens.welcomeLineWidth
                role: "body"
                wrapMode: Text.Wrap
                text: "One click each, and they update with everything else. The rest is in the Store."
            }
        }

        Row {
            id: cards
            width: parent.width
            spacing: Tokens.welcomeCardGap
            readonly property real cardWidth: (width - (appsPage.groups.length - 1) * spacing) / appsPage.groups.length

            Repeater {
                model: appsPage.groups
                ListCard {
                    required property var modelData
                    width: cards.cardWidth
                    title: modelData.title
                    sub: modelData.sub
                    iconSize: Tokens.welcomeAppIcon
                    lines: false
                    rows: appsPage.here ? appsPage.rowsOf(modelData) : []
                    onInstallAsked: id => flow.ask("install", id)
                }
            }
        }

        Txt {
            visible: appsPage.offline && !appsPage.catalogReady
            width: parent.width
            role: "sub"
            wrapMode: Text.Wrap
            text: "Connect to the internet to see these apps."
        }
    }
}
