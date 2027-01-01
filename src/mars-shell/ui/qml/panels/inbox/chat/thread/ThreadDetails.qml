pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: panel

    required property ChatView chatView
    readonly property bool shown: pane.shown
    property var info: ({})
    Topic { id: marksTopic; name: panel.shown && panel.chatView.chatId !== "" ? `inbox.chat_marks/${panel.chatView.service}/${panel.chatView.chatId}` : "" }
    readonly property var memberMarks: marksTopic.data.marks ?? {}
    property bool loading: false
    property string failed
    property int asking: 0
    readonly property string linkOffer: "Copy it, to share"
    property string linkSaid: linkOffer

    readonly property var known: Object.assign({ name: chatView.chat.name ?? "", picture: chatView.chat.picture ?? "",
                                                 group: chatView.group }, info)

    width: Tokens.detailsWidth
    visible: pane.shown || pane.moving

    function open(): void {
        pane.open()
        load()
    }
    function close(): bool {
        if (!pane.close())
            return false
        chatView.focusField()
        return true
    }
    function load(): void {
        asking += 1
        const mine = asking
        info = {}
        failed = ""
        loading = true
        Core.call("inbox.chat_info", chatView.args({}), (ok, answer) => {
            if (mine !== panel.asking)
                return
            Core.logged("inbox: chat_info")(ok, answer)
            panel.loading = false
            if (ok)
                panel.info = answer
            else
                panel.failed = `Couldn't get the details: ${answer.msg ?? ""}`
        })
    }
    function viewFace(): void { faceViewer.open() }
    function change(verb: string, extra: var): void { chatView.act(verb, extra, () => panel.load(), null) }
    function copyLink(): void {
        linkSaid = "Asking for it…"
        chatView.act("invite_link", {}, answer => {
            panel.chatView.copy(answer.link ?? "")
            panel.linkSaid = "Copied"
            linkReset.restart()
        }, () => panel.linkSaid = panel.linkOffer)
    }

    Timer { id: linkReset; interval: Tokens.copiedMs; onTriggered: panel.linkSaid = panel.linkOffer }
    Menu { id: detailsMenu }
    FaceViewer {
        id: faceViewer
        covered: panel.chatView.viewerHost ?? panel.chatView
        name: panel.known.name ?? ""
        picture: panel.known.picture ?? ""
        thumb: panel.chatView.chat.picture ?? ""
    }

    SidePane {
        id: pane
        width: panel.width
        height: panel.height
        title: "Details"
        onCloseAsked: panel.close()
        ScrollBox {
            width: pane.bodyWidth
            height: pane.bodyHeight
            maxHeight: height
            DetailsBody {
                x: Tokens.cardPad
                width: parent.width - 2 * Tokens.cardPad
                details: panel
                menu: detailsMenu
            }
        }
    }
}
