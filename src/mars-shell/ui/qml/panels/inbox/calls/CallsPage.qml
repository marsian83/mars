pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: page
    required property var phone
    required property string query
    property string part: "recent"
    property string currentId: ""
    readonly property bool searching: query !== ""
    readonly property bool peopleShown: searching || part === "people"
    readonly property ScrollList shownList: peopleShown ? people : calls
    readonly property var needs: phone.needs ?? []
    readonly property string device: phone.device_name ?? ""
    readonly property var sims: phone.sims ?? []
    readonly property string simLabel: sims.find(sim => sim.id === page.phone.default_sim)?.label ?? ""
    readonly property Topic shownTopic: peopleShown ? peopleTopic : callsTopic
    readonly property string vacancy: !shownTopic.ready || shownTopic.rows.count > 0 ? ""
                                    : peopleShown ? (needs.includes("contacts") ? allowLine("Contacts", "see people")
                                                     : searching ? "No one matches" : "No people with a phone number")
                                    : needs.includes("call_log") ? allowLine("Call logs", "see recent calls") : "No recent calls"

    onPeopleShownChanged: {
        currentId = ""
        dialer.clear()
    }
    onQueryChanged: currentId = ""

    function allowLine(permission: string, what: string): string {
        return `To ${what} here, allow ${permission} for Mars Link on ${page.device || "the phone"}`
    }
    function currentIndex(): int {
        return currentId === "" ? -1 : shownTopic.rows.indexOf(currentId)
    }
    function step(by: int): void {
        const next = currentIndex() + by
        if (next >= shownTopic.rows.count)
            return
        currentId = shownTopic.rows.get(next).id ?? ""
        if (currentId !== "")
            shownList.reveal(next)
    }
    function pickCurrent(): bool {
        const index = currentIndex()
        if (index < 0)
            return false
        shownList.reveal(index)
        currentId = ""
        if (peopleShown)
            pickPerson(people.itemAt(index) as PersonRow)
        else
            pickCall(callsTopic.rows.get(index))
        return true
    }
    function pickCall(call: var): void {
        dialer.dial(call.number ?? "", call.sim_id ?? "")
    }
    function pickPerson(row: PersonRow): void {
        if (row.numbers.length === 1)
            dialer.dial(row.numbers[0].number ?? "", "")
        else if (row.numbers.length > 1)
            offerNumbers(row, row.person)
    }
    function offerNumbers(row: Item, person: var): void {
        menu.under(row, (person.numbers ?? []).map(entry => [[Tokens.glyphVoiceCall, entry.number ?? "", entry.label ?? ""],
                                                            () => dialer.dial(entry.number ?? "", "")]), person.name ?? "")
    }

    Topic { id: callsTopic; name: page.peopleShown ? "" : "inbox.calls" }
    Topic {
        id: peopleTopic
        name: !page.peopleShown ? "" : page.searching ? `inbox.phone_people/search/${encodeURIComponent(page.query)}` : "inbox.phone_people"
    }
    CallDialer { id: dialer }

    Column {
        id: heading
        x: Tokens.inboxSideInset
        width: parent.width - 2 * Tokens.inboxSideInset
        spacing: Tokens.pad
        Segmented {
            objectName: "inbox.calls.part"
            Accessible.name: "Calls"
            visible: !page.searching
            choices: [{ key: "recent", name: "Recent" }, { key: "people", name: "People" }]
            chosen: page.part
            onPicked: key => page.part = key
        }
        Txt {
            width: parent.width
            visible: page.needs.includes("phone_calls")
            role: "caption"
            wrapMode: Text.WordWrap
            text: page.allowLine("Phone calls", "call")
        }
        Txt {
            width: parent.width
            visible: page.peopleShown && page.simLabel !== "" && page.sims.length > 1
            role: "caption"
            elide: Text.ElideRight
            text: `Calls go out on ${page.simLabel}`
        }
        Txt {
            width: parent.width
            visible: dialer.problem !== ""
            role: "danger"
            wrapMode: Text.WordWrap
            text: dialer.problem
        }
    }

    ScrollList {
        id: calls
        objectName: "inbox.calls"
        visible: !page.peopleShown
        y: heading.height + Tokens.chatTailGap
        width: parent.width
        height: parent.height - y
        model: callsTopic.rows
        delegate: CallRow {
            required property var row
            width: calls.width
            call: row
            held: page.currentId !== "" && page.currentId === row.id
            onPicked: page.pickCall(row)
        }
    }

    ScrollList {
        id: people
        objectName: "inbox.people"
        visible: page.peopleShown
        y: heading.height + Tokens.chatTailGap
        width: parent.width
        height: parent.height - y
        model: peopleTopic.rows
        delegate: PersonRow {
            id: personRow
            required property var row
            width: people.width
            person: row
            held: page.currentId !== "" && page.currentId === row.id
            onPicked: page.pickPerson(personRow)
        }
    }

    Txt {
        y: heading.height + Tokens.chatTailGap
        width: parent.width
        visible: page.vacancy !== ""
        role: "sub"
        topPadding: Tokens.inboxVacancyAbove
        leftPadding: Tokens.inboxVacancySide
        rightPadding: Tokens.inboxVacancySide
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        text: page.vacancy
    }

    Menu { id: menu }
}
