pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    id: format

    readonly property Topic regionTopic: Topic { name: "region" }
    readonly property string timeZone: regionTopic.data.time_zone ?? ""
    readonly property string zoneCity: regionTopic.data.time_zone_city ?? ""
    readonly property bool monthFirst: regionTopic.data.month_first ?? false
    readonly property int firstWeekday: Math.max(0, weekdayNames.indexOf(regionTopic.data.week_start ?? "monday"))
    readonly property var weekdayNames: ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]
    readonly property string datePattern: monthFirst ? "ddd MMM d" : "ddd d MMM"
    readonly property string dayPattern: monthFirst ? "MMM d" : "d MMM"
    readonly property string dayYearPattern: monthFirst ? "MMM d, yyyy" : "d MMM yyyy"
    readonly property string longDayPattern: monthFirst ? "MMMM d" : "d MMMM"
    readonly property string longDayYearPattern: monthFirst ? "MMMM d, yyyy" : "d MMMM yyyy"
    readonly property string weekdayPattern: monthFirst ? "dddd, MMMM d" : "dddd d MMMM"
    readonly property string weekdayYearPattern: monthFirst ? "dddd, MMMM d, yyyy" : "dddd d MMMM yyyy"
    readonly property string clockDayPattern: monthFirst ? "%a %b %-d" : "%a %-d %b"
    readonly property string clockWeekdayPattern: monthFirst ? "%A, %B %-d" : "%A %-d %B"
    readonly property bool hours24: regionTopic.data.hours24 ?? true
    readonly property string timePattern: hours24 ? "HH:mm" : "h:mm AP"
    readonly property string clockPattern: hours24 ? "%H:%M" : "%-I:%M"
    readonly property string barClockPattern: hours24 ? "%H:%M" : "%-I:%M %p"
    readonly property real dayMs: 86400000
    readonly property real minuteMs: 60000
    readonly property int noon: 12
    readonly property int samplePrice: 1500
    readonly property real hourMs: 3600000
    readonly property real gibibyte: 1073741824
    readonly property real terabyte: 1e12
    readonly property real oneTerabyteRounded: 0.995 * terabyte
    readonly property int dateFromDays: 7
    readonly property int namesAtMost: 3

    onTimeZoneChanged: Clock.readAgain()

    function barClock(minute: real): string {
        return Clock.format(barClockPattern, minute).trim()
    }
    function two(n: int): string {
        return String(n).padStart(2, "0")
    }
    function clock(seconds: real): string {
        const whole = isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0
        const hours = Math.floor(whole / 3600)
        const minutes = Math.floor(whole % 3600 / 60)
        return hours > 0 ? `${hours}:${two(minutes)}:${two(whole % 60)}` : `${minutes}:${two(whole % 60)}`
    }
    function duration(seconds: real): string {
        const minutes = Math.round(seconds / 60)
        if (minutes >= 1440 && minutes % 1440 === 0) {
            const days = minutes / 1440
            return days === 1 ? "1 day" : `${days} days`
        }
        if (minutes < 60)
            return `${minutes} min`
        return minutes % 60 === 0 ? `${minutes / 60} h` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`
    }
    function byteUnit(count: real): var {
        return count >= 1e9 ? ["GB", 1e9] : count >= 1e6 ? ["MB", 1e6] : ["KB", 1e3]
    }
    function byteAmount(count: real, unit: var): string {
        const amount = count / unit[1]
        if (unit[0] === "KB")
            return `${Math.max(1, Math.round(amount))}`
        return amount >= 10 ? `${Math.round(amount)}` : amount.toFixed(1)
    }
    function bytes(count: real): string {
        const unit = byteUnit(count)
        return `${byteAmount(count, unit)} ${unit[0]}`
    }
    function measured(count: real, partial: bool): string {
        return partial ? `${bytes(count)}+` : bytes(count)
    }
    function timeLeft(seconds: real): string {
        return seconds < 60 ? `${Math.max(1, Math.round(seconds))} s left` : `about ${duration(seconds)} left`
    }
    function bytesOf(done: real, total: real): string {
        const unit = byteUnit(total)
        return `${byteAmount(done, unit)} of ${byteAmount(total, unit)} ${unit[0]}`
    }
    function charge(charging: bool, seconds: var): string {
        if (!charging)
            return ""
        return seconds === null || seconds === undefined || seconds < 0 ? "Charging" : `Full in ${duration(seconds)}`
    }
    function laptopCharge(battery: var): string {
        const watts = battery.watts ?? 0
        const seconds = battery.seconds
        const known = seconds !== null && seconds !== undefined
        if (battery.draining)
            return known ? `Plugged in · draining to ${battery.limit}% · ${duration(seconds)}` : `Plugged in · draining to ${battery.limit}%`
        if (battery.charging)
            return watts > 0 ? `${charge(true, seconds)} · ${watts.toFixed(0)} W` : charge(true, seconds)
        if (battery.status === "Discharging" && known)
            return `${watts.toFixed(1)} W · ${duration(seconds)} left`
        if (battery.status === "Not charging")
            return battery.held ? `Plugged in · held at ${battery.limit}%` : "Plugged in · not charging"
        return battery.status === "Full" ? "Plugged in · full" : battery.status ?? ""
    }
    function laptopTooltip(battery: var): string {
        const detail = laptopCharge(battery)
        return battery.mode ? `${detail}\n${battery.mode} mode` : detail
    }
    function linkName(link: string): string {
        return ({ cable: "Cable", wifi: "Same Wi-Fi network", wifi_direct: "Direct link", bluetooth: "Bluetooth" })[link] ?? ""
    }
    function linkWay(link: string): string {
        return ({ cable: "Cable", wifi: "Wi-Fi", wifi_direct: "Direct Wi-Fi", bluetooth: "Bluetooth" })[link] ?? ""
    }
    function connectedBy(link: string): string {
        return link === "cable" ? "Connected with a cable" : `Connected over ${linkWay(link)}`
    }
    function deviceCalled(name: string): string {
        const owned = name.match(/^\S+['’]s\s+(.+)$/)
        return owned ? owned[1] : name
    }
    function blocked(code: string, control: string, name: string): string {
        const doing = ({
            sound: "play this laptop's sound on it",
            webcam: "use its camera here",
            microphone: "use its microphone here",
            pointer: "move your pointer onto it",
            extend: "extend your display to it"
        })[control] ?? "use this"
        const device = deviceCalled(name)
        if (code === "app")
            return `Update Mars Link on the ${device} to ${doing}.`
        if (code === "route")
            return `Plug in the ${device}'s cable or connect it over Bluetooth to ${doing}.`
        if (code === "silent")
            return `The ${device} isn't responding.`
        return `The ${device} can't do this right now.`
    }
    function degrees(celsius: real): string {
        return `${Math.round(celsius)} °C`
    }
    function storage(free: real, total: real): string {
        return `${driveSize(free)} free of ${driveSize(total)}`
    }
    function driveSize(count: real): string {
        if (count <= 0)
            return "0 GB"
        return count >= oneTerabyteRounded ? `${Number((count / terabyte).toFixed(1))} TB` : bytes(count)
    }
    function memory(installed: real): string {
        return `${Math.round(installed / gibibyte)} GB`
    }
    function lastSeen(seconds: var): string {
        return seconds ? `Last seen ${since(seconds * 1000)}` : "Not nearby"
    }
    function lookWords(look: string): string {
        return ({ looking: "Looking…", not_found: "Not found" })[look] ?? ""
    }
    function seenOrLook(seconds: var, look: string): string {
        if (look === "looking" || (look !== "" && !seconds))
            return lookWords(look)
        return [lookWords(look), lastSeen(seconds)].filter(part => part !== "").join(" · ")
    }
    function dateAgo(seconds: real): string {
        return shortDate(new Date(Date.now() - seconds * 1000), "MMM yyyy")
    }
    function shortDate(when: date, otherYear: string): string {
        return Qt.formatDate(when, when.getFullYear() === new Date().getFullYear() ? dayPattern : otherYear)
    }
    function longDate(when: date): string {
        return Qt.formatDate(when, when.getFullYear() === new Date().getFullYear() ? longDayPattern : longDayYearPattern)
    }
    function longDateTime(when: date): string {
        return `${longDate(when)}, ${timeOfDay(when)}`
    }
    function ago(seconds: real): string {
        if (seconds < 60)
            return "just now"
        if (seconds >= dateFromDays * dayMs / 1000)
            return dateAgo(seconds)
        if (seconds >= dayMs / 1000) {
            const days = Math.floor(seconds * 1000 / dayMs)
            return days === 1 ? "1 day ago" : `${days} days ago`
        }
        return `${duration(seconds)} ago`
    }
    function since(ms: real): string {
        void Clock.minute
        return ago((Date.now() - ms) / 1000)
    }
    function recent(ms: real): string {
        void Clock.minute
        const when = new Date(ms)
        return Date.now() - ms < hourMs ? since(ms)
             : daysBack(when) === 0 ? `at ${timeOfDay(when)}`
             : modified(ms)
    }
    function joined(ms: real): string {
        return ms ? `Joined ${since(ms)}` : "Never joined"
    }
    function lastJoined(ms: real): string {
        if (!ms)
            return "Never"
        return capitalised(since(ms))
    }
    function capitalised(words: string): string {
        return words.charAt(0).toUpperCase() + words.slice(1)
    }
    function timeOfDay(when: date): string {
        return Qt.formatTime(when, timePattern)
    }
    function until(seconds: real): string {
        const when = new Date(seconds * 1000)
        if (when - Date.now() <= dayMs)
            return timeOfDay(when)
        return daysBack(when) === -1 ? `tomorrow, ${timeOfDay(when)}` : dateTime(when)
    }
    function wallTime(text: string): string {
        const [hour, minute] = text.split(":").map(Number)
        return timeOfDay(new Date(2000, 0, 1, hour, minute))
    }
    function halfHours(chosen: string, otherEnd: string): var {
        const offered = Array.from({ length: 48 }, (_, half) => `${two(Math.floor(half / 2))}:${half % 2 ? "30" : "00"}`)
            .filter(time => time !== otherEnd)
        if (chosen && !offered.includes(chosen))
            offered.push(chosen)
        return offered.sort().map(time => [wallTime(time), time])
    }
    function wallClock(minute: real, offset: int): var {
        const wall = new Date((minute + offset) * minuteMs)
        return { date: new Date(wall.getUTCFullYear(), wall.getUTCMonth(), wall.getUTCDate(), noon),
                 hour: wall.getUTCHours(), minute: wall.getUTCMinutes() }
    }
    function hourDigits(hour: int, twentyFour: bool): string {
        return twentyFour ? two(hour) : String(hour % noon || noon)
    }
    function halfOfDay(hour: int, twentyFour: bool): string {
        return twentyFour ? "" : hour < noon ? "AM" : "PM"
    }
    function timeOf(wall: var, twentyFour: bool): string {
        return `${hourDigits(wall.hour, twentyFour)}:${two(wall.minute)} ${halfOfDay(wall.hour, twentyFour)}`.trim()
    }
    function timeAt(minute: real, offset: int): string {
        return timeOf(wallClock(minute, offset), hours24)
    }
    function leftToRight(foreign: string): string {
        return `\u200E\u2068${foreign}\u2069`
    }
    function sampleOf(localeId: string, paper: string): string {
        void Clock.day
        const name = localeId.split(/[.@]/)[0]
        const locale = Qt.locale(name)
        const known = locale.name === name
        const date = known ? new Date().toLocaleDateString(locale, Locale.LongFormat) : ""
        const price = known ? samplePrice.toLocaleCurrencyString(locale) : ""
        return [date, price, paper !== "" ? `${paper} paper` : ""].filter(part => part !== "").map(leftToRight).join(", ")
    }
    function day(when: date): string {
        const diff = -daysBack(when)
        return diff === 0 ? "Today" : diff === 1 ? "Tomorrow" : diff === -1 ? "Yesterday" : Qt.formatDate(when, datePattern)
    }
    function dateTime(when: date): string {
        return `${Qt.formatDate(when, datePattern)}, ${timeOfDay(when)}`
    }
    function daysBack(when: date): int {
        void Clock.day
        return Math.round((new Date().setHours(0, 0, 0, 0) - new Date(when).setHours(0, 0, 0, 0)) / dayMs)
    }
    function exposure(photo: var): string {
        const tenths = value => Number(value.toFixed(1))
        const shutter = photo.shutter >= 1 ? `${tenths(photo.shutter)} s` : `1/${Math.round(1 / photo.shutter)} s`
        return [photo.aperture ? `f/${tenths(photo.aperture)}` : "",
                photo.shutter ? shutter : "",
                photo.iso ? `ISO ${photo.iso}` : "",
                photo.focal ? `${tenths(photo.focal)} mm` : ""].filter(part => part !== "").join(" · ")
    }
    function photoFacts(photo: var): list<var> {
        if (!photo)
            return []
        return [["Taken", photo.taken ? modified(new Date(photo.taken).getTime()) : ""],
                ["Camera", photo.camera ?? ""],
                ["Lens", photo.lens ?? ""],
                ["Exposure", exposure(photo)]].filter(fact => fact[1] !== "")
    }
    function modified(ms: real): string {
        const when = new Date(ms)
        const back = daysBack(when)
        return back === 0 ? `Today ${timeOfDay(when)}` : back === 1 ? `Yesterday ${timeOfDay(when)}`
             : back < dateFromDays ? `${Qt.formatDate(when, "ddd")} ${timeOfDay(when)}`
             : shortDate(when, dayYearPattern)
    }
    function dayGroup(ms: real): string {
        const back = daysBack(new Date(ms))
        return back === 0 ? "Today" : back === 1 ? "Yesterday" : back < dateFromDays ? "Earlier this week" : "Earlier"
    }
    function baseName(path: string): string {
        const shown = Shell.shownPath(path)
        return shown.slice(shown.lastIndexOf("/") + 1)
    }
    function escaped(text: string): string {
        return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }
    function number(n: real): string {
        return Number(n).toLocaleString(Qt.locale(), "f", 0)
    }
    function count(n: int, one: string, many: string): string {
        return n === 1 ? `1 ${one}` : `${number(n)} ${many}`
    }
    function names(people: list<string>, count: int): string {
        const shown = people.slice(0, namesAtMost)
        const others = Math.max(count, people.length) - shown.length
        if (others > 0)
            return `${shown.join(", ")} and ${others} ${others === 1 ? "other" : "others"}`
        return listed(shown)
    }
    function listed(words: list<string>): string {
        return words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`
    }
    function plain(text: string): string {
        return text.normalize("NFD").replace(/[\u0300-\u036f’']/g, "").toLowerCase().trim()
    }
    function personName(person: var): string {
        return (person?.full_name || person?.name) ?? ""
    }
    function failure(reply: var): string {
        return reply.msg ?? reply.code ?? ""
    }
    function storeStage(job: var): string {
        const step = job.step
        switch (job.stage) {
        case "waiting_lock": return "Waiting for another install to finish"
        case "waiting_other": return "Another package manager is running"
        case "auth": return "Waiting for your password"
        case "plan": return "Getting ready"
        case "download": return job.bytes_total > 0 ? `Downloading · ${bytesOf(job.bytes_done, job.bytes_total)}` : "Downloading"
        case "build": return step ? `Building ${step.package} · ${step.n} of ${step.of}` : "Building"
        case "install": return "Installing"
        case "remove": return "Removing"
        case "elsewhere": return "Busy in another Store window"
        }
        return ""
    }
    function storeGlyph(app: var): string {
        return (app.glyph ?? "") !== "" ? app.glyph : app.extension === true ? Tokens.glyphExtensions : ""
    }
    function storeSpokenName(app: var): string {
        return app.extension === true ? `${app.name ?? ""}, extension` : app.name ?? ""
    }
    function nameIn(path: var): string {
        return path ? baseName(path) || path : ""
    }
    function jobVerb(kind: string): string {
        return ({ copy: "Copying", move: "Moving", duplicate: "Duplicating", link: "Linking",
                  trash: "Moving to Trash", delete: "Deleting", undo: "Undoing", restore: "Putting back",
                  purge: "Deleting", empty: "Emptying the Trash", permissions: "Changing permissions",
                  extract: "Extracting", archive_edit: "Updating", compress: "Compressing" })[kind] ?? "Copying"
    }
    function stemLength(name: string): int {
        const compressedTar = /\.tar\.(gz|bz2|xz|zst)$/i.exec(name)
        const dot = compressedTar && compressedTar.index > 0 ? compressedTar.index : name.lastIndexOf(".")
        return dot > 0 ? dot : name.length
    }
    function fileKind(kind: string): string {
        return ({ folder: "Folder", image: "Image", video: "Video", audio: "Audio", pdf: "PDF document",
                  document: "Document", spreadsheet: "Spreadsheet", slides: "Presentation", text: "Text",
                  code: "Code", archive: "Archive" })[kind] ?? "File"
    }
    function inUseName(app: var): string {
        return app.site ?? app.name ?? "An app"
    }
    function inBrowser(app: var): string {
        if (!app.site || !app.name)
            return ""
        const tabs = (app.tabs ?? []).length
        return tabs > 1 ? ` in ${tabs} ${app.name} tabs` : ` in ${app.name}`
    }
    function inUseWhat(share: var): string {
        return share.kind === "window" ? `the window “${share.target}”`
             : share.kind === "workspace" ? `workspace ${share.target}`
             : "your screen"
    }
    function inUseDoing(app: var): string {
        const shares = app.shares ?? []
        const what = shares.length === 0 ? "your screen"
                   : inUseWhat(shares[0]) + (shares.length > 1 ? ` and ${shares.length - 1} more` : "")
        if (app.picture)
            return `Took a picture of ${what}${inBrowser(app)}`
        const verb = app.portal ? "sharing" : "recording"
        const doing = app.live ? `${verb.charAt(0).toUpperCase()}${verb.slice(1)} ${what}` : `Stopped ${verb} ${what}`
        return doing + inBrowser(app)
    }
    function cameraDoing(app: var): string {
        return (app.live ? "Using your camera" : "Stopped using your camera") + inBrowser(app)
    }
    function microphoneDoing(app: var): string {
        return (app.live ? "Using your microphone" : "Stopped using your microphone") + inBrowser(app)
    }
    function inUseKinds(camera: bool, microphone: bool, screen: bool): string {
        const kinds = [camera ? "camera" : "", microphone ? "microphone" : "", screen ? "screen" : ""].filter(kind => kind !== "")
        const said = names(kinds, kinds.length)
        return said === "" ? "" : `${said.charAt(0).toUpperCase()}${said.slice(1)} in use`
    }
    function inUseSentence(apps: var, doing: var, what: string): string {
        return apps.length === 0 ? ""
             : apps.length === 1 ? `${inUseName(apps[0])} · ${doing(apps[0])}`
             : `${apps.length} ${apps.every(app => app.site) ? "sites" : "apps"} ${apps.every(app => app.live) ? "are using" : "used"} your ${what}`
    }
    function inUseRecently(entry: var): string {
        const did = entry.camera ? "Used your camera" : entry.microphone ? "Used your microphone" : entry.picture ? "Took a picture of your screen" : "Used your screen"
        return `${did}${inBrowser(entry)} · ${since(entry.at * 1000)}`
    }

    function wallpaperStays(wallpaper: var): string {
        if (Tokens.reducedMotion)
            return "Reduce motion keeps the wallpaper still"
        return Tokens.depthMapUrl(wallpaper).toString() === "" ? "This wallpaper has no depth to move" : ""
    }
}
