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
    readonly property bool pageReady: appTopic.data.ready === true && appTopic.data.gone !== true
    readonly property bool canInstall: offer !== null && catalogReady && pageReady && !appTopic.data.installed
    readonly property bool installEnded: offer !== null && installing === offer.id && flow.jobEnded
                                         && flow.job.id !== staleJob && (flow.job.apps ?? []).includes(appId)
    readonly property int choices: offer !== null && offer.can_show ? 3 : 2
    property string installing
    property string staleJob
    property string cancelled
    property string problem
    property bool catalogAsked: false

    function fileName(): string {
        const files = offer?.files ?? []
        const first = (files[0] ?? "").split("/").pop()
        return files.length > 1 ? `${first} and ${files.length - 1} more` : first
    }
    function words(): string {
        if (installing !== "")
            return `Installing ${offer.app_name}`
        if (canInstall)
            return `${offer.app_name} can open them.`
        if (offline && !catalogReady)
            return "Connect to the internet to install an app for them."
        if (!catalogReady)
            return "Checking the Store"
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
        Launch.call("handlers.open", { paths: row.files, without_offer: true }, (ok, reply) => {
            if (ok)
                openWith.putAway()
            else
                openWith.problem = `${row.app_name} is installed, but it didn't open ${row.files.length > 1 ? "them" : "the file"}.`
        })
        flow.dismissEndedJob()
    }
    function fetchCatalog(): void {
        if (!isOpen || !backendReady || catalogReady || offline || catalogAsked)
            return
        catalogAsked = true
        Core.call("store.catalog", {}, Core.logged("open with: fetch the Store's catalog"))
    }

    onOfferIdChanged: {
        installing = ""
        problem = ""
    }
    onInstallEndedChanged: if (installEnded) finishInstall()
    onBackendReadyChanged: fetchCatalog()
    onCatalogReadyChanged: fetchCatalog()
    onOfflineChanged: fetchCatalog()
    onAskedChanged: {
        if (asked.length === 0 && prompts.ready)
            close()
    }
    onGone: {
        cancelOffer()
        installing = ""
        problem = ""
        catalogAsked = false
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
                    visible: openWith.installing !== "" || (!openWith.catalogReady && !openWith.offline)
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
                    text: "Cancel"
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
                    width: parent.each
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    enabled: openWith.canInstall && openWith.installing === ""
                    kind: "primary"
                    text: "Install"
                    onClicked: openWith.install()
                }
            }
        }
    }
}
