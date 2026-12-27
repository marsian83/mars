pragma ComponentBehavior: Bound
import QtQuick

Sheet {
    id: openWith
    name: "openwith"

    readonly property var asked: prompts.list.filter(p => p.kind === "open.install")
    readonly property var offer: asked.length > 0 ? asked[0] : null
    readonly property string offerId: offer?.id ?? ""
    readonly property string appId: offer?.app ?? ""
    readonly property bool backendReady: storeTopic.data.backend === "ready"
    readonly property bool catalogReady: storeTopic.data.catalog?.ready === true
    readonly property bool offline: storeTopic.data.online === false
    readonly property bool storeFailed: storeTopic.data.backend === "failed"
    readonly property bool pageReady: catalogReady && appTopic.data.ready === true
    readonly property bool refreshing: storeTopic.data.catalog?.refreshing === true
    readonly property bool storeHasApp: pageReady && appTopic.data.gone !== true
    readonly property bool checking: !storeFailed && !storeHasApp
                                     && (!backendReady || !catalogAnswered || refreshing || (catalogReady && !pageReady))
    readonly property bool canInstall: offer !== null && storeHasApp && !offline && !appTopic.data.installed
    readonly property bool showsInstall: canInstall || checking || installing !== "" || opening
    readonly property bool installEnded: offer !== null && installing === offer.id && flow.jobEnded
                                         && flow.job.id !== staleJob && (flow.job.apps ?? []).includes(appId)
    readonly property int choices: 1 + (offer?.can_show === true ? 1 : 0) + (showsInstall ? 1 : 0)
    readonly property bool installTurns: installing !== "" && flow.turns
    property string installing
    property string staleJob
    property string cancelled
    property string problem
    property bool catalogAsked: false
    property bool catalogAnswered: false
    property bool opening: false

    function fileName(): string {
        const files = offer?.files ?? []
        const first = (files[0] ?? "").split("/").pop()
        return files.length > 1 ? `${first} and ${files.length - 1} more` : first
    }
    function words(): string {
        if (installTurns)
            return `Installing ${offer.app_name}`
        if (opening)
            return `Opening ${offer.app_name}`
        if (canInstall)
            return `${offer.app_name} can open them.`
        if (checking)
            return "Checking the Store"
        if (appTopic.data.installed)
            return `${offer.app_name} is installed. Pick it with Open With in Files.`
        if (offline)
            return "Connect to the internet to install an app for them."
        if (storeFailed || !pageReady)
            return "The Store isn't available right now."
        return "The Store has no app for them."
    }
    function install(): void {
        problem = ""
        installing = offer.id
        staleJob = flow.job.id ?? ""
        flow.ask("install", offer.app)
    }
    function showInFiles(): void {
        const path = offer.files[0]
        putAway()
        Launch.call("spawn.open", { uri: path, without_offer: true }, Core.logged("open with: show the file in its folder"))
    }
    function cancelOffer(): void {
        if (offer === null || offer.id === cancelled)
            return
        cancelled = offer.id
        Core.call("prompt.cancel", { id: offer.id }, Core.logged("open with: put the prompt away"))
    }
    function putAway(): void {
        cancelOffer()
        close()
    }
    function finishInstall(): void {
        const row = offer
        const stage = flow.job.stage
        installing = ""
        if (stage !== "done") {
            if (stage === "failed")
                problem = flow.job.error?.msg ?? `${row.app_name} wasn't installed.`
            return
        }
        opening = true
        Launch.call("handlers.open", { paths: row.files, without_offer: true }, (ok, reply) => {
            openWith.opening = false
            if (ok)
                openWith.putAway()
            else
                openWith.problem = `${row.app_name} is installed, but it didn't open ${row.files.length > 1 ? "them" : "the file"}.`
        })
        flow.dismissEndedJob()
    }
    function forgetCatalog(): void {
        catalogAsked = false
        catalogAnswered = false
    }
    function fetchCatalog(): void {
        if (!isOpen || !backendReady || catalogAsked)
            return
        catalogAsked = true
        const log = Core.logged("open with: refresh the Store's catalog")
        Core.call("store.catalog", {}, (ok, reply) => {
            openWith.catalogAnswered = true
            log(ok, reply)
        })
    }

    onOfferIdChanged: {
        installing = ""
        problem = ""
    }
    onInstallEndedChanged: if (installEnded) finishInstall()
    onBackendReadyChanged: {
        if (!backendReady)
            forgetCatalog()
        fetchCatalog()
    }
    onAskedChanged: {
        if (asked.length === 0 && prompts.ready)
            close()
    }
    onGone: {
        cancelOffer()
        installing = ""
        problem = ""
        opening = false
        forgetCatalog()
    }
    onOpening: fetchCatalog()

    Topic { id: prompts; name: "prompts" }
    Topic { id: storeTopic; name: openWith.isOpen ? "store" : "" }
    Topic { id: appTopic; name: openWith.isOpen && openWith.appId !== "" ? "store.app/" + openWith.appId : "" }
    PlanFlow {
        id: flow
        follows: openWith.isOpen || openWith.installing !== ""
        seeing: openWith.isOpen
        onDropped: openWith.installing = ""
    }

    Glass {
        Column {
            id: column
            width: Tokens.authWidth
            topPadding: Tokens.authPadTop
            leftPadding: Tokens.authPadSide
            rightPadding: Tokens.authPadSide
            bottomPadding: Tokens.authPadBottom

            readonly property real inner: width - leftPadding - rightPadding

            Txt {
                width: column.inner
                role: "headline"
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                text: openWith.offer ? `No app opens ${openWith.offer.noun}` : ""
            }
            Item { width: 1; height: Tokens.authLineGap }
            Txt {
                width: column.inner
                role: "caption"
                elide: Text.ElideMiddle
                horizontalAlignment: Text.AlignHCenter
                text: openWith.fileName()
            }
            Item { width: 1; height: Tokens.authLineGap }
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: Tokens.controlGap
                Spinner {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: openWith.installTurns || openWith.opening || openWith.checking
                    spinning: visible
                }
                Txt {
                    width: Math.min(implicitWidth, column.inner)
                    role: "sub"
                    wrapMode: Text.Wrap
                    text: openWith.offer ? openWith.words() : ""
                }
            }
            Item { width: 1; height: Tokens.authStatusAbove; visible: problemText.visible }
            Txt {
                id: problemText
                visible: openWith.problem !== ""
                width: column.inner
                role: "danger"
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                text: openWith.problem
            }
            Item { width: 1; height: Tokens.authButtonsAbove }
            Row {
                spacing: Tokens.authButtonGap
                readonly property real each: (column.inner - spacing * (openWith.choices - 1)) / openWith.choices
                Button {
                    objectName: "openwith.cancel"
                    width: parent.each
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    filled: true
                    text: openWith.showsInstall ? "Cancel" : "Close"
                    onClicked: openWith.putAway()
                }
                Button {
                    objectName: "openwith.show"
                    visible: openWith.offer?.can_show === true
                    width: parent.each
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    filled: true
                    text: "Show in Files"
                    onClicked: openWith.showInFiles()
                }
                Button {
                    objectName: "openwith.install"
                    visible: openWith.showsInstall
                    width: parent.each
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    enabled: openWith.canInstall && openWith.installing === "" && !openWith.opening
                    kind: "primary"
                    text: "Install"
                    onClicked: openWith.install()
                }
            }
        }
    }
}
