pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: inbox
    name: "messages"
    appId: "com.marslinux.inbox"
    title: "Inbox"
    implicitWidth: Tokens.inboxWindowWidth
    implicitHeight: Tokens.inboxWindowHeight

    readonly property bool isOpen: shown
    signal gone()
    onShownChanged: shown ? opened() : forget()

    readonly property var overview: overviewTopic.data
    readonly property var services: servicesTopic.list
    readonly property bool anyConnected: services.some(service => service.state === "connected")
    readonly property RowModel rows: keptChats.rows
    readonly property string rowsName: shownChats.name
    readonly property bool hasMore: shownChats.list.some(row => row.type === "more")
    readonly property var you: shownChats.list.find(row => row.type === "me") ?? null
    readonly property var hiddenInAll: (overview.views ?? []).filter(line => line?.account === true && line.in_all === false).map(line => line.view)
    readonly property var statusServices: (overview.status_services ?? []).filter(service => view === "all" ? hiddenInAll.indexOf(service) < 0 : view === service)
    readonly property bool statusShown: statusServices.length > 0
    readonly property var statusPeople: statusTopic.list.filter(person => statusServices.indexOf(person.service) >= 0)

    property string view: "all"
    readonly property bool callsView: view === "calls"
    readonly property var phone: phoneTopic.data
    readonly property bool callsShown: shown && callsView && phone.on === true
    property bool callsSeenSent: false
    onCallsShownChanged: seeCalls()
    property bool archived: false
    property string query: ""
    property string searchText: ""
    property int limit: Tokens.inboxPage
    property int folder: 0
    property var chosen: null
    property string page: "nothing"
    property bool placed: false
    readonly property bool topicsReady: servicesTopic.ready && overviewTopic.ready
    readonly property var drafts: pane.thread.drafts
    property string found: ""
    property var newMail: ({ service: "", chat: "" })
    property string pageService: ""
    readonly property var shownView: (overview.views ?? []).find(line => line !== null && line.view === view) ?? ({})
    readonly property bool finding: found !== "" && !archived && !shownChats.name.endsWith(`/find/${encodeURIComponent(found)}`)

    readonly property string chatsMode: archived ? "/archived"
                                      : found !== "" ? `/find/${encodeURIComponent(found)}`
                                      : query !== "" ? `/search/${encodeURIComponent(query)}`
                                      : folder !== 0 ? `/folder/${folder}` : ""

    function followServices(): void {
        const named = new Set(services.map(service => service.name))
        if (shownView.account === true && !named.has(view))
            switchTo("all")
        if (chosen && !named.has(chosen.service))
            showAccounts()
    }
    onServicesChanged: followServices()
    function followViews(): void {
        if (overviewTopic.ready && view !== "all" && !(overview.views ?? []).some(line => line !== null && line.view === view))
            switchTo("all")
    }
    onOverviewChanged: followViews()
    onTopicsReadyChanged: placeFirstPage()

    function open(words: var): void {
        const asked = words ? Array.from(words) : []
        if (shown)
            raise()
        shown = true
        Shell.setShown(name, true)
        const third = asked[2] ?? ""
        const repliesTo = asked[3] ?? ""
        const photo = asked.length >= 2 && third !== "" && third !== "replies"
        if (photo && !(chosen && chosen.service === asked[0] && chosen.chat === asked[1]))
            pane.thread.listHeld = true
        if (asked.length === 1)
            goTo(asked[0])
        if (asked.length >= 2)
            pick({ service: asked[0], chat: asked[1] })
        if (third === "replies" && repliesTo !== "")
            pane.thread.openRepliesIn(asked[1], repliesTo)
        else if (third !== "" && third !== "replies")
            pane.thread.view(third)
    }
    function goTo(place: string): void {
        if (place === "accounts") {
            placed = true
            showAccounts()
            return
        }
        if (page === "accounts")
            page = "nothing"
        side.clearSearch()
        switchTo(place)
    }
    function opened(): void {
        side.clearSearch()
        limit = Tokens.inboxPage
        placed = false
        placeFirstPage()
        if (!chosen)
            side.focusSearch()
    }
    function placeFirstPage(): void {
        if (placed || !topicsReady)
            return
        placed = true
        if (page !== "thread")
            page = anyConnected && !overview.accounts_first ? "nothing" : "accounts"
    }
    function forget(): void {
        side.closeMenus()
        if (chosen)
            closeChat()
        archived = false
        query = ""
        found = ""
        searchTimer.stop()
        gone()
    }
    function typed(text: string): void {
        searchText = text.trim()
        found = ""
        searchTimer.restart()
    }
    function findEverywhere(): void {
        if (!shownView.finds || archived || searchText === "")
            return
        searchTimer.stop()
        query = searchText
        found = searchText
        limit = Tokens.inboxPage
    }
    function switchTo(next: string): void {
        view = next
        found = ""
        folder = 0
        archived = false
        limit = Tokens.inboxPage
    }
    function seeCalls(): void {
        if (!callsShown || (phone.missed ?? 0) === 0) {
            callsSeenSent = false
        } else if (!callsSeenSent) {
            callsSeenSent = true
            Core.call("inbox.calls_seen", {}, Core.logged("inbox: calls_seen"))
        }
    }
    function showAsked(): void {
        if (chatsTopic.name === "" || chatsTopic.ready)
            shownChats.name = chatsTopic.name
    }
    function showMore(): void {
        if (chatsTopic.ready)
            limit += Tokens.inboxPage
    }
    function showArchived(on: bool): void {
        archived = on
        limit = Tokens.inboxPage
    }
    function pick(chat: var): void {
        if (chat.kind === "mail-draft") {
            openNewMail(chat.service, chat.chat)
            return
        }
        const opens = chat.opens ?? null
        chosen = { service: chat.service, chat: opens?.chat || chat.chat }
        page = "thread"
        pane.thread.focusField()
        if (opens?.parent)
            pane.thread.openRepliesIn(chosen.chat, opens.parent)
        else if (opens?.message)
            pane.thread.seek(opens.message, chat.ts ?? 0)
    }
    function attachTo(chat: var, urls: var): void {
        pick(chat)
        pane.thread.attachDropped(urls)
    }
    function startNew(action: string, service: string): void {
        if (action === "new_mail") {
            openNewMail(service, "")
            return
        }
        chosen = null
        pageService = service
        page = action
    }
    function viewOfKey(key: int): string {
        const typed = key === Qt.Key_QuoteLeft ? "`" : key >= Qt.Key_1 && key <= Qt.Key_9 ? String(key - Qt.Key_0) : ""
        const line = typed === "" ? null : (overview.views ?? []).find(each => each !== null && each.key === typed)
        return line ? line.view : ""
    }
    function openNewMail(service: string, chat: string): void {
        if (page === "compose")
            page = "nothing"
        chosen = null
        newMailDraft.begin(service, chat, true)
        newMail = { service: service, chat: chat }
        page = "compose"
    }
    function closeChat(): void {
        chosen = null
        page = "nothing"
        side.focusSearch()
    }
    function showAccounts(): void {
        chosen = null
        page = "accounts"
    }
    function showStarred(): void {
        chosen = null
        page = "starred"
    }
    function openStatus(person: var): void { statusViewer.show(statusPeople, person) }
    function postStatus(service: string): void {
        const yours = statusPeople.find(person => person.me && person.service === service)
        const line = (overview.views ?? []).find(each => each !== null && each.view === service) ?? ({})
        statusComposer.show(service, (yours?.text_posts ?? line.status_text) !== false)
    }
    function startCall(video: bool): void {
        if (!chosen)
            return
        Core.call("inbox.call_start", { service: chosen.service, chat: chosen.chat, video: video }, (ok, reply) => {
            if (!ok)
                pane.head.callFailed(reply.msg ?? reply.code ?? "")
        })
    }
    function stepBack(): bool {
        if (!archived && searchText !== "") {
            side.clearSearch()
        } else if (chosen && pane.thread.stepBack()) {
            return true
        } else if (chosen) {
            closeChat()
        } else if (archived) {
            showArchived(false)
        } else if (["starred", "accounts", "compose", "browse", "new_channel"].includes(page) && anyConnected) {
            page = "nothing"
        } else {
            close()
        }
        return true
    }

    Timer {
        id: searchTimer
        interval: Tokens.inboxSearchSettleMs
        onTriggered: {
            inbox.query = inbox.searchText
            inbox.limit = Tokens.inboxPage
        }
    }
    MailDraft { id: newMailDraft }
    onPageChanged: if (page !== "compose") newMailDraft.begin("", "", false)
    Topic { id: overviewTopic; name: "inbox.overview" }
    Topic { id: servicesTopic; name: "inbox.services" }
    Topic { id: phoneTopic; name: inbox.shown ? "inbox.phone" : ""; onChanged: inbox.seeCalls() }
    Topic {
        id: chatsTopic
        name: inbox.shown && !inbox.callsView ? `inbox.chats/${inbox.view}/${inbox.limit}${inbox.chatsMode}` : ""
        onChanged: inbox.showAsked()
        onListChanged: inbox.showAsked()
    }
    Topic { id: shownChats }
    KeptRows { id: keptChats; from: shownChats.rows }
    Topic { id: statusTopic; name: inbox.shown && inbox.statusShown ? "inbox.status" : "" }

    TextZoomKeys { active: !statusComposer.visible && !statusViewer.visible }

    FocusScope {
        id: keys
        objectName: "inbox.keys"
        width: inbox.width
        height: inbox.height
        focus: true
        Keys.onPressed: event => {
            if (statusComposer.visible || statusViewer.visible)
                return
            const keyedView = event.modifiers & Qt.ControlModifier ? inbox.viewOfKey(event.key) : ""
            if (keyedView !== "") {
                inbox.switchTo(keyedView)
                event.accepted = true
            } else if (event.key === Qt.Key_Escape) {
                event.accepted = inbox.stepBack()
            } else if (event.key === Qt.Key_F && (event.modifiers & Qt.ControlModifier) && inbox.chosen) {
                pane.thread.openFind()
                event.accepted = true
            } else if (event.key === Qt.Key_N && (event.modifiers & Qt.ControlModifier) && inbox.shownView.compose) {
                inbox.openNewMail(inbox.view, "")
                event.accepted = true
            }
        }

        InboxSide {
            id: side
            host: inbox
            width: sideEdge.paneWidth
            height: parent.height
        }

        InboxPane {
            id: pane
            host: inbox
            mailDraft: newMailDraft
            viewerHost: keys
            x: side.width
            width: parent.width - x
            height: parent.height
        }
        PaneEdge {
            id: sideEdge
            name: "inbox.side"
            standard: Tokens.inboxSide
            least: Tokens.inboxSideLeast
            most: Tokens.inboxSideMost
            room: parent.width - Tokens.inboxPaneLeast
            x: side.width - width / 2
            height: parent.height
        }

        StatusViewer { id: statusViewer; anchors.fill: parent; onAddAsked: inbox.postStatus(statusViewer.person.service ?? "") }
        StatusComposer { id: statusComposer; anchors.fill: parent }
    }
}
