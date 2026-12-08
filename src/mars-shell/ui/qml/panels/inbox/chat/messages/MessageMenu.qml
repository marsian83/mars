pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: messageMenu

    required property ChatView chatView
    property var message: ({})
    property Item anchorRow: null
    property var infoRows: []
    property var people: []
    property var peopleYours: []
    property bool peopleMarked: true
    property var peopleTakeBack: () => {}

    function prepare(about: var, row: Item): void {
        message = about
        anchorRow = row
        menu.held = row
        const id = about.id ?? ""
        const answerable = about.kind !== "deleted" && !id.startsWith("call-") && !id.startsWith("sending-")
        menu.overChoices = answerable && !chatView.mail && chatView.chat.kind !== "scheduled" ? reactions : null
    }
    function openAt(about: var, row: Item, at: Item, x: real, y: real, link: string): void {
        prepare(about, row)
        menu.popup(at, x, y, linkChoices(link).concat(choicesFor(about)), "")
    }
    function openUnder(about: var, row: Item, button: Item): void {
        prepare(about, row)
        menu.under(button, choicesFor(about), "")
    }
    function react(about: var, row: Item, bubble: Item): void {
        prepare(about, row)
        menu.over(bubble, [], "")
    }
    function showInfo(about: var, rows: var): void {
        infoRows = rows
        menu.overChoices = infoCard
        menu.under(anchorRow ?? chatView, [], "")
    }
    function showPeople(about: var, anchor: Item, groups: var, yours: var, marked: bool, takeBack: var): void {
        message = about
        anchorRow = null
        menu.held = null
        people = groups
        peopleYours = yours
        peopleMarked = marked
        peopleTakeBack = takeBack
        menu.overChoices = peopleCard
        menu.under(anchor, [], "")
    }
    function showReactors(about: var, pill: Item, list: var): void {
        const groups = list.map(([emoji, names]) => [emoji, names.map(name => ({ name: name, picture: "" }))])
        const yours = (about.reaction_pills ?? []).filter(pill => pill.mine).map(pill => pill.emoji)
        showPeople(about, pill, groups, yours, true, emoji => chatView.react(about.id, emoji))
    }
    function sendable(about: var): bool {
        const id = about.id ?? ""
        return chatView.group && !about.me && (about.sender ?? "") !== ""
            && !id.startsWith("sending-") && !id.startsWith("call-") && !about.opens
    }
    function openSender(about: var, anchor: Item): void {
        if (!sendable(about))
            return
        message = about
        anchorRow = null
        menu.held = null
        menu.overChoices = senderCard
        const name = about.who ?? about.name ?? ""
        menu.under(anchor, [[`Message ${name}`, () => chatView.openChat(about.sender)]], "")
    }

    function linkChoices(link: string): var {
        if (link === "" || link.startsWith("mention:"))
            return []
        if (link.startsWith("mailto:"))
            return [["Copy address", () => chatView.copy(link.slice("mailto:".length).split("?")[0])], null]
        return [["Copy link", () => chatView.copy(link)], null]
    }
    function mediaCopy(about: var): string {
        const kind = about.kind ?? ""
        if (kind === "video")
            return about.gif ? "Copy GIF" : "Copy video"
        return kind === "image" ? "Copy image" : kind === "sticker" ? "Copy sticker" : ""
    }
    function choicesFor(about: var): var {
        const id = about.id ?? ""
        const now = Date.now() / 1000
        const copy = ["Copy", () => chatView.copy(about.text ?? "")]
        if (id.startsWith("sending-"))
            return about.ticks === "failed" ? [["Send again", () => chatView.sendAgain(about)], copy, null,
                                               ["Delete", () => chatView.dropUnsent(about), "danger"]]
                                            : [copy]
        if (chatView.mail)
            return mailChoices(about, copy)
        if (chatView.chat.kind === "scheduled")
            return scheduledChoices(about, copy)
        const known = !id.startsWith("call-") && about.kind !== "deleted"
        const text = (about.kind ?? "text") === "text"
        const answer = !known ? []
                     : chatView.repliesOffered ? [["Reply in thread", () => chatView.openReplies(about)]]
                     : [["Reply", () => chatView.reply(about)]]
        const acts = []
        if (text && about.text)
            acts.push(copy)
        const copyable = mediaCopy(about)
        if (known && copyable !== "") {
            acts.push([copyable, () => chatView.copyMedia(about)])
            if (about.caption)
                acts.push(["Copy caption", () => chatView.copy(about.caption)])
        }
        if (known && about.fetching)
            acts.push(["Stop download", () => chatView.stopFetch(about)])
        if (known && chatView.fetchable(about.kind ?? ""))
            acts.push(["Save As…", () => chatView.saveAs(about)])
        if (known)
            acts.push(["Forward…", () => chatView.forwardMessage(about)])
        if (chatView.selectable(about))
            acts.push(["Select", () => chatView.startSelecting(about)])
        if (about.me && text && now < (about.edit_until ?? 0))
            acts.push(["Edit", () => chatView.edit(about)])
        if (known) {
            acts.push([about.starred ? "Unstar" : "Star", () => chatView.act("star", { message: id, starred: !about.starred }, null, null)])
            acts.push(chatView.pins.some(pin => pin.id === id)
                      ? ["Unpin", () => chatView.act("pin_message", { message: id, length: "" }, null, null)]
                      : ["Pin…", ["Pin for", pinLengths(id)]])
            if (about.me)
                acts.push(["Info", () => chatView.act("message_info", { message: id }, answer => showInfo(about, answer.sections ?? []), null)])
        }
        const whom = [["Delete for me", () => chatView.act("delete", { message: id, everyone: false }, null, null), "danger"]]
        if (known && about.me && now < (about.delete_until ?? 0))
            whom.unshift(["Delete for everyone", () => chatView.act("delete", { message: id, everyone: true }, null, null), "danger"])
        const groups = [answer, acts, [["Delete…", ["Delete this message?", whom], "danger"]]].filter(group => group.length)
        return groups.reduce((all, group) => all.length ? all.concat([null], group) : group, [])
    }
    function mailChoices(about: var, copy: var): var {
        const id = about.id ?? ""
        const mail = about.mail ?? ({})
        const acts = [[mail.starred ? "Unstar" : "Star", () => chatView.act("star", { message: id, starred: !mail.starred }, null, null)]]
        if (mail.original)
            acts.push(["Open original", () => chatView.openOriginal(about)])
        if (about.text)
            acts.push(copy)
        if (labels.offered)
            acts.push(labels.entry(chatView.chatId, chatView.chatState.labels ?? []))
        const trash = [["Move to Trash", () => chatView.act("delete", { message: id, everyone: false }, null, null), "danger"]]
        return [["Reply", () => chatView.reply(about)], ["Reply all", () => chatView.replyAll(about)], null]
            .concat(acts, [null, ["Move to Trash…", ["Move this mail to the Trash?", trash], "danger"]])
    }
    function scheduledChoices(about: var, copy: var): var {
        const id = about.id ?? ""
        const gone = [["Delete", () => chatView.act("delete", { message: id, everyone: true }, null, null), "danger"]]
        return [["Send now", () => chatView.act("reschedule", { id: id, at: 0 }, null, null)],
                ["Edit time…", () => later.ask(anchorRow ?? chatView, "Send at", "Reschedule", at => chatView.act("reschedule", { id: id, at: at }, null, null))],
                copy, null, ["Delete…", ["Delete this scheduled message?", gone], "danger"]]
    }
    function pinLengths(id: string): var {
        return [[Format.duration(86400), "day"], [Format.duration(7 * 86400), "week"], [Format.duration(30 * 86400), "month"]]
            .map(([name, length]) => [name, () => chatView.act("pin_message", { message: id, length: length }, null, null)])
    }

    Menu { id: menu }
    ScheduleMenu { id: later }
    LabelChoices { id: labels; service: messageMenu.chatView.mail ? messageMenu.chatView.service : "" }

    Component {
        id: reactions
        ReactionRow {
            more: false
            Component.onCompleted: popIn()
            onPicked: emoji => {
                menu.leave()
                messageMenu.chatView.react(messageMenu.message.id, emoji)
            }
        }
    }
    Component {
        id: infoCard
        MessageInfoCard { rows: messageMenu.infoRows }
    }
    Component {
        id: peopleCard
        PeopleCard {
            groups: messageMenu.people
            yours: messageMenu.peopleYours
            marked: messageMenu.peopleMarked
            onTakeBack: key => {
                messageMenu.peopleTakeBack(key)
                menu.leave()
            }
        }
    }
    Component {
        id: senderCard
        SenderCard { message: messageMenu.message; chatView: messageMenu.chatView }
    }
}
