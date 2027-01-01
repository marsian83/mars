pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: cal
    name: "calendar"
    contentReady: events.ready

    readonly property int cardWidth: 320
    readonly property int agendaMax: 260
    readonly property string googleSettings: "https://calendar.google.com/calendar/r/settings"
    readonly property var monthNames: ["January", "February", "March", "April", "May", "June", "July",
                                       "August", "September", "October", "November", "December"]

    readonly property var summary: info.data
    readonly property var eventRows: events.list
    readonly property string today: summary.today ?? ""
    property string selected: ""
    property int year: 0
    property int month: 0
    property var days: []
    property bool adding: false
    property string addError: ""
    property bool awaitingLink: false

    function iso(d: date): string {
        const p = n => (n < 10 ? "0" : "") + n
        return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`
    }
    function parse(s: string): date { return new Date(Number(s.slice(0, 4)), Number(s.slice(5, 7)) - 1, Number(s.slice(8, 10))) }
    function addDays(s: string, n: int): string { const d = parse(s); d.setDate(d.getDate() + n); return iso(d) }
    function gridDays(y: int, m: int): var {
        const first = new Date(y, m - 1, 1)
        const back = (first.getDay() - Format.firstWeekday + 7) % 7
        const out = []
        for (let i = 0; i < 42; ++i)
            out.push(iso(new Date(y, m - 1, 1 - back + i)))
        return out
    }
    function dayTitle(s: string): string { return Format.day(parse(s)) }

    function showMonth(y: int, m: int, dir: int): void {
        year = y
        month = m
        days = gridDays(y, m)
        monthPage.months.show({ year: y, month: m, days: days }, dir)
        Qt.callLater(fillMarks)
    }
    function showToday(): void {
        showMonth(Number(today.slice(0, 4)), Number(today.slice(5, 7)), 0)
        selected = today
    }
    function select(s: string, dir: var): void {
        if (s === "")
            return
        selected = s
        const y = Number(s.slice(0, 4)), m = Number(s.slice(5, 7))
        if (y !== year || m !== month)
            showMonth(y, m, dir === null ? (y * 12 + m > year * 12 + month ? 1 : -1) : dir)
    }
    function stepMonth(n: int): void {
        const k = year * 12 + month - 1 + n
        const y = Math.floor(k / 12), m = k % 12 + 1
        const last = new Date(y, m, 0).getDate()
        const t = parse(today)
        const want = (y === t.getFullYear() && m === t.getMonth() + 1) ? today : iso(new Date(y, m - 1, 1))
        selected = Number(want.slice(8, 10)) <= last ? want : iso(new Date(y, m - 1, last))
        showMonth(y, m, n)
    }

    function fillMarks(): void {
        const marks = {}
        for (const r of eventRows) {
            if (r.kind !== "event")
                continue
            const colours = marks[r.day] ?? []
            colours.push(r.color)
            marks[r.day] = colours
        }
        if (monthPage.months.current)
            monthPage.months.current.marks = marks
    }

    function reply(what: string): var { return Core.logged(`calendar: ${what}`) }
    function join(item: var): void {
        Launch.call("calendar.join", { id: item.id, link: item.link }, reply("join"))
        close()
    }
    function cancelTimer(item: Item, id: string, title: string): void {
        confirmMenu.confirm(item, "Cancel timer", `Cancel “${title}”?`, () => Core.call("launcher.cancel_timer", { id: id }, reply("cancel")))
    }
    function removeCalendar(item: Item, id: string, name: string): void {
        confirmMenu.confirm(item, "Remove", `Remove “${name}”?`, () => Core.call("calendar.remove", { id: id }, reply("remove")))
    }
    function linkOf(text: string): string {
        const t = text.trim()
        return /^(https?|webcals?):\/\/\S+$/.test(t) ? t : ""
    }
    function addCalendar(): void {
        const url = linkOf(listPage.adder.text)
        if (url === "" || adding)
            return
        adding = true
        addError = ""
        Core.call("calendar.add", { url: url }, (ok, r) => {
            cal.adding = false
            if (!ok) {
                cal.addError = r.msg ?? "Couldn't open that link"
                return
            }
            listPage.adder.text = ""
            pages.home()
        })
    }
    function clipboardLink(): string {
        const text = Shell.clipboardText()
        const url = linkOf(text)
        return url !== "" && (url.indexOf(".ics") >= 0 || url.indexOf("/ical/") >= 0 || text.trim().startsWith("webcal")) ? url : ""
    }
    function openCalendars(prefill: string): void {
        addError = ""
        pages.enter("calendars")
        listPage.adder.focusField()
        if (prefill !== "")
            listPage.adder.text = prefill
        else if (listPage.adder.text === "")
            listPage.adder.text = clipboardLink()
    }
    function askedLink(words: var): string {
        const word = words.length > 0 ? String(words[0]) : ""
        return linkOf(word.replace(/^[A-Za-z]+/, scheme => scheme.toLowerCase()))
    }
    function showAskedLink(words: var): void {
        const link = askedLink(words)
        if (link === "")
            return
        addError = ""
        pages.enter("calendars")
        listPage.adder.text = link
    }
    function getLink(): void {
        Launch.call("spawn.open", { uri: googleSettings }, reply("google"))
        awaitingLink = true
        close()
    }

    onAgain: words => showAskedLink(words)
    onOpening: words => {
        pages.startAt("main")
        if (today !== "")
            showToday()
        if (awaitingLink) {
            awaitingLink = false
            const url = clipboardLink()
            if (url !== "")
                openCalendars(url)
        }
        showAskedLink(words)
    }
    onKeyPressed: event => {
        if (pages.current !== "main") {
            if (event.key === Qt.Key_Escape)
                event.accepted = pages.stepBack()
            return
        }
        const step = { [Qt.Key_Left]: -1, [Qt.Key_Right]: 1, [Qt.Key_Up]: -7, [Qt.Key_Down]: 7 }[event.key]
        if (step !== undefined)
            select(addDays(selected, step), null)
        else if (event.key === Qt.Key_PageUp || event.key === Qt.Key_PageDown)
            stepMonth(event.key === Qt.Key_PageUp ? -1 : 1)
        else if (event.key === Qt.Key_Home)
            select(today, null)
        else
            return
        event.accepted = true
    }
    onTodayChanged: {
        if (!isOpen || today === "")
            return
        if (month === 0) {
            showToday()
            return
        }
        const was = selected
        showMonth(year, month, 0)
        if ([addDays(today, -1), today, addDays(today, 1)].includes(was))
            select(today, 0)
    }

    Menu { id: confirmMenu }

    Topic { id: info; name: "calendar" }
    Topic {
        id: events
        name: cal.inUse && cal.days.length ? `calendar.events/${cal.days[0]}/${cal.days[41]}` : ""
    }
    onEventRowsChanged: fillMarks()

    PanelCard {
        id: card
        cardWidth: cal.cardWidth

        Pages {
            id: pages
            width: card.contentWidth
            mainName: "Calendar"

            MonthPage { id: monthPage; calendar: cal }
            CalendarListPage { id: listPage; calendar: cal }
        }
    }
}
