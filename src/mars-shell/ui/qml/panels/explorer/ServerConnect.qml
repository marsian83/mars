pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: sheet

    required property string window
    required property FileBrowser browser
    property string address: ""
    property string server: ""
    property bool waiting: false
    property string notice: ""
    property int shookAt: 0

    readonly property Topic connecting: Topic { name: sheet.waiting ? "drives.connecting" : "" }
    readonly property var row: connecting.list.find(each => each.window === sheet.window) ?? null
    readonly property var ask: row?.ask ?? null
    readonly property string page: ask ? ask.kind : waiting ? "waiting" : "address"

    function choose(): void {
        notice = ""
        open()
        choosing.start(address)
    }
    function connect(typed: string): void {
        notice = ""
        address = typed
        server = ""
        shookAt = 0
        waiting = true
        open()
        Core.call("drives.connect", { uri: typed, window: sheet.window }, (ok, reply) => sheet.ended(ok, reply))
    }
    function ended(ok: bool, reply: var): void {
        waiting = false
        if (!isOpen)
            return
        if (ok) {
            close()
            browser.goTo(reply.path)
            return
        }
        if (reply.code === "canceled")
            return
        notice = Format.failure(reply)
        Qt.callLater(choosing.start, address)
    }
    function answer(given: var): void {
        if (!row)
            return
        notice = ""
        Core.call("drives.answer", Object.assign({ id: row.id }, given), (ok, reply) => {
            if (!ok)
                sheet.notice = Format.failure(reply)
        })
    }
    function cancelConnection(): void {
        if (waiting)
            Core.send("drives.cancel", { window: sheet.window })
    }
    function shown(): void {
        if (page === "login")
            loginPage.start()
        if (ask?.kind === "login" && ask.failed > shookAt) {
            shookAt = ask.failed
            shake()
        }
    }

    title: page === "address" ? "Connect to Server"
         : page === "waiting" ? `Connecting to “${server || address}”…`
         : ask.title !== "" ? ask.title : `Connect to “${server}”`
    scrimDismisses: page === "address" || page === "waiting"
    onAskChanged: Qt.callLater(shown)
    onRowChanged: if (row) server = row.server
    onDismissed: cancelConnection()
    Component.onDestruction: cancelConnection()

    ServerAddress {
        id: choosing
        width: parent.width
        visible: sheet.page === "address"
        following: sheet.isOpen && sheet.page === "address"
        onChosen: address => sheet.connect(address)
    }
    Row {
        visible: sheet.page === "waiting"
        spacing: Tokens.iconGap
        Spinner {
            width: Tokens.iconSize
            height: Tokens.iconSize
            spinning: sheet.page === "waiting"
        }
        Txt {
            role: "sub"
            text: sheet.address
        }
    }
    ServerLogin {
        id: loginPage
        width: parent.width
        visible: sheet.page === "login"
        ask: sheet.page === "login" ? sheet.ask : null
        onAnswered: given => sheet.answer(given)
    }
    Txt {
        width: parent.width
        visible: sheet.page === "question"
        role: "sub"
        wrapMode: Text.Wrap
        text: sheet.ask?.message ?? ""
    }
    Txt {
        width: parent.width
        visible: text !== ""
        role: "danger"
        wrapMode: Text.Wrap
        text: sheet.notice !== "" ? sheet.notice
            : sheet.page === "login" && sheet.ask.failed > 0 ? "Wrong user or password, try again" : ""
    }

    buttons: [
        Button {
            visible: sheet.page !== "question"
            filled: true
            text: "Cancel"
            onClicked: sheet.dismiss()
        },
        Repeater {
            model: sheet.page === "question" ? sheet.ask.choices : []
            Button {
                required property string modelData
                required property int index
                filled: index > 0
                kind: index === 0 ? "primary" : "plain"
                text: modelData
                onClicked: sheet.answer({ choice: index })
            }
        },
        Button {
            visible: sheet.page === "address" || sheet.page === "login"
            kind: "primary"
            text: "Connect"
            enabled: sheet.page === "address" ? choosing.typed !== "" : loginPage.ready
            onClicked: sheet.page === "address" ? sheet.connect(choosing.typed) : loginPage.answer()
        }
    ]
}
