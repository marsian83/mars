pragma ComponentBehavior: Bound
import QtQuick

ScrollBox {
    id: page
    property bool shown: false
    readonly property var accounts: accountsTopic.data
    readonly property bool installed: accounts.installed !== false
    readonly property var connectedNames: accountRows.filter(account => account.ask === "" && account.state === "connected").map(account => account.name)
    readonly property var accountRows: accounts.accounts ?? []
    readonly property var addable: accounts.addable ?? []
    property var linking: []
    property var laid: []
    signal linked()

    function keysOf(account: var): var {
        return (account.key ?? "") !== "" ? [["Ctrl", account.key]] : []
    }
    function movedAsAsked(): bool {
        const names = laid.map(account => account.name)
        names.splice(accountOrder.to, 0, names.splice(accountOrder.from, 1)[0])
        return accountRows.length === names.length && accountRows.every((account, i) => account.name === names[i])
    }
    function lay(): void {
        const left = accountOrder.settling && movedAsAsked() ? accountOrder.leftovers() : null
        if (accountOrder.from < 0)
            laid = accountRows
        if (left)
            accountOrder.carryOn(left)
    }
    function arrange(from: int, to: int): void {
        const names = laid.map(account => account.name)
        names.splice(to, 0, names.splice(from, 1)[0])
        command("inbox.order", { services: names })
    }
    function rowHeights(): var {
        return laid.map((account, i) => accountRepeater.itemAt(i)?.height ?? 0)
    }

    function removalWords(account: var): string {
        return account.linked_by_phone ? `Remove ${account.title}? The phone unlinks this computer` : `Remove ${account.title}?`
    }
    function command(verb: string, args: var): void { Core.call(verb, args, Core.logged(`inbox: ${verb}`)) }
    function add(row: Item, app: var): void {
        const go = () => command("inbox.account_add", { unit: app.unit })
        if ((app.caution ?? "") !== "")
            menu.confirm(row, "Add Anyway", app.caution, go)
        else
            go()
    }
    function followLinking(): void {
        if (linking.some(name => page.connectedNames.indexOf(name) >= 0))
            linked()
        linking = accountRows.filter(account => ["scan", "password", "sign_in", "workspace", "zen"].includes(account.ask)).map(account => account.name)
    }
    onAccountRowsChanged: {
        followLinking()
        lay()
    }
    onShownChanged: if (shown) linking = []
    Component.onCompleted: lay()

    maxHeight: height

    Topic { id: accountsTopic; name: page.shown ? "inbox.accounts" : "" }
    Reorder {
        id: accountOrder
        onMoved: (from, to) => page.arrange(from, to)
        onFromChanged: page.lay()
    }
    Menu { id: menu }

    Column {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(Tokens.accountsWidth, page.width)
        topPadding: Tokens.accountsAbove
        bottomPadding: Tokens.accountsBelow

        Txt { x: Tokens.pad; role: "display"; text: "Accounts" }
        Txt {
            x: Tokens.pad
            width: parent.width - 2 * Tokens.pad
            topPadding: Tokens.heroAbove
            bottomPadding: Tokens.accountsIntroBelow
            role: "sub"
            wrapMode: Text.Wrap
            text: page.installed ? "Each account's chats and mail come here."
                                 : "Its accounts can be added once it's ready."
        }
        Group {
            width: parent.width
            visible: !page.installed
            SettingsRow {
                size: "tall"
                lead: Tokens.glyphInbox
                title: "Building the inbox"
                sub: "The first build takes a few minutes after setup. Open this again then."
            }
        }
        Header { first: true; visible: page.installed && page.accountRows.length > 0; text: "Your Accounts" }
        Group {
            width: parent.width
            visible: page.installed && page.accountRows.length > 0
            Repeater {
                id: accountRepeater
                model: page.laid
                AccountRow {
                    id: accountRow
                    required property var modelData
                    required property int index
                    account: modelData
                    keys: page.keysOf(modelData)
                    order: accountOrder
                    place: index
                    count: page.laid.length
                    spans: page.rowHeights
                    transform: Reordered { order: accountOrder; index: accountRow.index }
                    onRemoveAsked: (row, account) => menu.confirm(row, "Remove", page.removalWords(account), () => page.command("inbox.account_remove", { name: account.name }))
                    onCancelled: account => page.command("inbox.account_remove", { name: account.name })
                    onAddAsked: account => page.command("inbox.account_add", { unit: account.unit })
                }
            }
        }
        Header { first: page.accountRows.length === 0; visible: page.installed && page.addable.length > 0; text: "Add an Account" }
        Group {
            width: parent.width
            visible: page.installed && page.addable.length > 0
            Repeater {
                model: page.addable
                SettingsRow {
                    id: addRow
                    required property var modelData
                    objectName: "inbox.add." + modelData.unit
                    size: "tall"
                    lead: modelData.glyph ?? ""
                    leadClass: "badge"
                    leadTint: modelData.tint ?? ""
                    title: modelData.name ?? ""
                    sub: modelData.sub ?? ""
                    subTone: modelData.error ? "danger" : ""
                    subLead: modelData.adding ? spinner : null
                    clickable: !modelData.adding
                    extra: modelData.adding ? null : addWord
                    onClicked: page.add(addRow, addRow.modelData)
                    Component { id: spinner; Spinner { spinning: true } }
                    Component { id: addWord; Txt { role: "strong"; color: Theme.accent; text: "Add" } }
                }
            }
        }
    }
}
