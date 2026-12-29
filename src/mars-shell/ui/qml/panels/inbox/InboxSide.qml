pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: side
    required property InboxWindow host
    readonly property var views: host.overview.views ?? []
    readonly property var viewNamed: host.shownView
    readonly property bool findsHere: !!viewNamed.finds && !host.archived
    readonly property bool accountView: isAccount(host.shownView)
    readonly property bool searching: host.query !== "" || host.archived

    function focusSearch(): void { search.input.forceActiveFocus() }
    function clearSearch(): void { search.text = "" }
    function isAccount(view: var): bool {
        return view?.account === true
    }
    function allFilterChoices(): var {
        return views.filter(view => side.isAccount(view)).map(view => {
            let shown = view.in_all
            const toggle = () => {
                shown = !shown
                Core.call("inbox.show_in_all", { service: view.view, shown: shown })
            }
            return [[view.glyph, view.name, "", view.picture ?? ""], toggle, shown ? "checked" : "unchecked"]
        })
    }
    function keysOf(view: var): var {
        return (view.key ?? "") !== "" ? ["Ctrl", view.key] : []
    }
    function switcherChoices(): var {
        return views.map(view => view === null ? null
            : [[view.glyph, view.name, view.unread, view.picture ?? "", keysOf(view)], () => side.host.switchTo(view.view)]
                .concat(view.view === side.host.view ? ["current"] : [])
                .concat(side.isAccount(view) ? ["movable"] : []))
    }
    function accountNames(): var {
        return views.filter(view => side.isAccount(view)).map(view => view.view)
    }
    function openSwitcher(): void {
        switcherShown = true
        menu.under(switcher, switcherChoices(), "")
    }
    function arrange(from: int, to: int): void {
        const names = accountNames()
        names.splice(to, 0, names.splice(from, 1)[0])
        askedOrder = names
        Core.call("inbox.order", { services: names }, Core.logged("inbox: order"))
    }
    function followViews(): void {
        if (!menu.open || !switcherShown)
            return
        if (menu.arrangement.settling && accountNames().join("\n") === askedOrder.join("\n"))
            menu.rearranged(switcherChoices())
        else if (!menu.arrangement.settling)
            menu.choices = switcherChoices()
    }
    function createTip(entry: var): string {
        return entry.action === "new_mail" ? `${entry.label} (Ctrl+N)` : entry.label
    }
    function create(entry: var): void {
        side.host.startNew(entry.action, side.host.view)
    }
    function offerCreates(): void {
        const creates = side.viewNamed.creates ?? []
        if (creates.length === 1)
            create(creates[0])
        else
            menu.under(creator, creates.map(entry => [entry.label, () => side.create(entry)]), "")
    }
    property bool switcherShown: false
    property var askedOrder: []
    onViewsChanged: followViews()

    Column {
        id: heading
        x: Tokens.inboxSideX
        y: Tokens.inboxSideTop
        width: side.width - 2 * Tokens.inboxSideX
        spacing: Tokens.pad

        Item {
            width: parent.width
            height: switcher.height
            MenuTitle {
                id: switcher
                objectName: "inbox.switcher"
                x: Tokens.inboxSideInset
                text: side.host.archived ? "Archived" : (side.viewNamed.name ?? "")
                onClicked: side.openSwitcher()
            }
            Button {
                id: allFilter
                objectName: "inbox.allFilter"
                anchors.right: parent.right
                anchors.rightMargin: Tokens.inboxSideInset
                anchors.verticalCenter: parent.verticalCenter
                visible: side.host.view === "all" && !side.host.archived && side.allFilterChoices().length > 1
                kind: "icon"
                width: Tokens.threadHeadButton
                height: Tokens.threadHeadButton
                glyph: Tokens.glyphFilter
                glyphSize: Tokens.glyph
                glyphColor: side.host.hiddenInAll.length > 0 ? Theme.accent : "transparent"
                onClicked: {
                    side.switcherShown = false
                    menu.under(allFilter, side.allFilterChoices(), "Show in All")
                }
                tip: "Choose accounts"
            }
            Button {
                id: creator
                readonly property var creates: side.viewNamed.creates ?? []
                objectName: "inbox.create"
                anchors.right: parent.right
                anchors.rightMargin: Tokens.inboxSideInset
                anchors.verticalCenter: parent.verticalCenter
                visible: creates.length > 0 && !side.host.archived
                kind: "icon"
                width: Tokens.threadHeadButton
                height: Tokens.threadHeadButton
                glyph: Tokens.glyphPlus
                glyphSize: Tokens.glyph
                onClicked: {
                    side.switcherShown = false
                    side.offerCreates()
                }
                tip: creator.creates.length === 1 ? side.createTip(creator.creates[0]) : "New"
            }
        }
        Field {
            id: search
            objectName: "inbox.search"
            x: Tokens.inboxSideInset
            width: parent.width - 2 * Tokens.inboxSideInset
            visible: !side.host.archived
            kind: "search"
            placeholder: side.host.callsView ? "Search people" : side.accountView ? `Search ${side.viewNamed.name ?? ""}` : "Search"
            onTextChanged: side.host.typed(text)
            onAccepted: side.host.findEverywhere()
            onKeyPressed: event => {
                const callsPage = callsLoader.item as CallsPage
                if (callsPage && (event.key === Qt.Key_Down || event.key === Qt.Key_Up)) {
                    callsPage.step(event.key === Qt.Key_Down ? 1 : -1)
                    event.accepted = true
                } else if (callsPage && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
                    event.accepted = callsPage.pickCurrent()
                } else if (event.key === Qt.Key_Down || event.key === Qt.Key_Up) {
                    rows.step(event.key === Qt.Key_Down ? 1 : -1)
                    event.accepted = true
                } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && rows.current >= 0) {
                    side.host.pick(rows.chatAt(rows.current))
                    rows.current = -1
                    event.accepted = true
                }
            }
        }
        Txt {
            x: Tokens.inboxSideInset
            width: parent.width - 2 * Tokens.inboxSideInset
            visible: side.findsHere && side.host.searchText !== ""
            role: "caption"
            elide: Text.ElideRight
            text: side.host.found !== "" ? `Results from all of ${side.viewNamed.name ?? ""}` : `Enter searches all of ${side.viewNamed.name ?? ""}`
        }
        FolderBar {
            x: Tokens.inboxSideInset
            width: parent.width - 2 * Tokens.inboxSideInset
            service: side.accountView && !side.host.archived ? side.host.view : ""
            chosen: side.host.folder
            onPicked: folder => side.host.folder = folder
        }
        StatusStrip {
            width: parent.width
            visible: side.host.statusShown && !side.searching
            people: side.host.statusPeople
            services: side.host.statusServices
            lines: side.views
            posting: side.accountView
            onOpened: person => side.host.openStatus(person)
            onPostAsked: service => side.host.postStatus(service)
        }
    }

    ScrollBox {
        id: list
        objectName: "inbox.chats"
        visible: !side.host.callsView
        x: Tokens.inboxSideX
        y: heading.y + heading.height + Tokens.chatTailGap
        width: side.width - 2 * Tokens.inboxSideX
        height: foot.y - y
        maxHeight: height
        ChatRows {
            id: rows
            visible: !finding.shown
            rows: side.host.rows
            topic: side.host.rowsName
            drafts: side.host.drafts
            chosenId: side.host.chosen ? `${side.host.chosen.service}/${side.host.chosen.chat}` : ""
            takesFiles: true
            onPicked: chat => side.host.pick(chat)
            onFilesDropped: (chat, urls) => side.host.attachTo(chat, urls)
            onMenuAsked: (chat, row, x, y) => chatMenu.offer(chat, row, x, y)
        }
        Connections {
            target: list.flick
            function onContentYChanged(): void {
                const flick = list.flick
                if (side.host.hasMore && flick.contentY > flick.contentHeight - flick.height - Tokens.inboxMoreReach)
                    side.host.showMore()
            }
        }
    }

    Loader {
        id: callsLoader
        x: Tokens.inboxSideX
        y: list.y
        width: list.width
        height: list.height
        active: side.host.callsView
        sourceComponent: CallsPage {
            phone: side.host.phone
            query: side.host.query
        }
    }

    Column {
        id: foot
        y: side.height - height
        width: side.width
        Hairline { width: foot.width }
        Item { width: 1; height: Tokens.inboxFootGap }
        MeRow {
            id: you
            objectName: "inbox.me"
            x: Tokens.inboxSideX
            width: foot.width - 2 * Tokens.inboxSideX
            visible: side.host.you !== null && !side.host.callsView
            row: side.host.you ?? ({})
            service: side.host.you?.service ?? ""
            onClicked: meMenu.offer(you, you.me)
        }
        Row {
            id: footer
            x: Tokens.inboxSideX + Tokens.inboxSideInset
            width: foot.width - 2 * x
            readonly property real besideArchived: (width - archived.width) / 2
            Button {
                id: accounts
                objectName: "inbox.accounts"
                glyph: Tokens.glyphAccounts
                text: "Accounts"
                most: footer.besideArchived
                onClicked: side.host.showAccounts()
            }
            Item { width: footer.width - accounts.width - (archived.visible ? archived.width : 0) - starred.width; height: 1 }
            Button {
                id: archived
                objectName: "inbox.archived"
                visible: !side.host.callsView
                glyph: side.host.archived ? Tokens.glyphBack : Tokens.glyphArchive
                swap: GlyphSwap { among: [Tokens.glyphBack, Tokens.glyphArchive] }
                text: side.host.archived ? "Back to chats" : "Archived"
                onClicked: side.host.showArchived(!side.host.archived)
            }
            Button {
                id: starred
                objectName: "inbox.starred"
                glyph: Tokens.glyphStarred
                text: "Starred"
                most: footer.besideArchived
                onClicked: side.host.showStarred()
            }
        }
        Item { width: 1; height: Tokens.inboxSideX }
    }

    Hairline {
        vertical: true
        anchors.right: parent.right
        height: parent.height
    }

    Pending { id: finding; active: side.host.finding }
    Spinner {
        anchors.horizontalCenter: list.horizontalCenter
        y: list.y + Tokens.inboxVacancyAbove
        visible: finding.shown
        spinning: finding.shown
    }

    function closeMenus(): void {
        for (const shownMenu of [chatMenu, meMenu, menu].filter(each => each.open))
            shownMenu.dismiss()
    }

    ChatMenu { id: chatMenu }
    MeMenu {
        id: meMenu
        workspaces: side.views.filter(view => view !== null && !!view.availability).length
    }
    Menu {
        id: menu
        onMoved: (from, to) => side.arrange(from, to)
        onClosed: side.switcherShown = false
    }
}
