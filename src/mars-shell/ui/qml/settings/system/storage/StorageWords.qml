import QtQuick

QtObject {
    id: words

    readonly property var titles: ({
        trash: "Trash", app_downloads: "App downloads", old_builds: "Old project builds", project_downloads: "Downloads for projects",
        shaders: "Game shaders", browser_caches: "Browser caches", compiler_cache: "Saved compiler work",
        installers: "Installers in Downloads",
        games: "Games", mars_builds: "Mars build folders", projects: "Projects", coding_tools: "Coding tools", ai_models: "AI models",
        downloads: "Downloads", videos: "Videos", music: "Music", pictures: "Pictures", documents: "Documents", files: "Other files",
        apps: "Apps", app_data: "What apps saved", mars: "Mars", swap: "Extra memory", logs: "Logs and temporary files",
        kept_back: "Kept free by the disk"
    })
    readonly property var subs: ({
        app_downloads: "Old versions, and apps you removed",
        shaders: "Steam makes them again, so games may load slower once",
        browser_caches: "Sites load slower once",
        compiler_cache: "Builds take longer once",
        files: "The rest of your home folder",
        apps: "Everything you installed",
        app_data: "Settings, accounts and history",
        mars: "The system and what it needs",
        swap: "A file Mars uses when memory runs out",
        logs: "They clean themselves up",
        kept_back: "So Mars still works when it’s full",
        rest: "What Mars couldn’t look into"
    })
    readonly property var untilCounted: ({
        old_builds: "Projects you haven’t touched in a month. They can be built again.",
        project_downloads: "The tools fetch them again",
        coding_tools: "What you build apps with",
        ai_models: "What apps downloaded to run on this computer",
        projects: "Code you work on",
        installers: "Files that install an app",
        partial_downloads: "Files that never arrived whole",
        unused_swap: "Room for when memory runs out"
    })
    readonly property var insideNames: ({
        logs: "Logs", mars: "Previews and other small caches", crashes: "Crash reports", temporary: "Temporary files", steam: "Steam and Proton", saves: "What games saved"
    })
    readonly property var restNames: ({ games: "Smaller games", apps: "Smaller apps", projects: "Smaller projects" })
    readonly property var partNames: ({ start_up: "Start-up", windows: "Windows", mars: "Mars", other: "Other", unused: "Unused" })
    readonly property string nothingToFree: "Shared with things that stay, so removing it frees nothing"
    readonly property real smallestShown: 1e6
    readonly property int mostNamed: 2
    readonly property int mostAskedAbout: 40
    readonly property int hoursOfADay: 24

    function title(row: var): string {
        const several = row.items > 1
        switch (row.id) {
        case "unused_swap": return several ? "Swap files nothing seems to use" : "A swap file nothing seems to use"
        case "partial_downloads": return several ? "Unfinished downloads" : "An unfinished download"
        case "rest": return row.names.length > 0 ? capital(`${row.names.join(", ")} and other things`) : "Other things"
        }
        return titles[row.id] ?? row.id
    }
    function capital(line: string): string {
        return line.charAt(0).toUpperCase() + line.slice(1)
    }
    function sub(row: var): string {
        const lacksNames = ["project_downloads", "coding_tools", "ai_models"].includes(row.id) && row.names.length === 0
        if (untilCounted[row.id] && (row.items === 0 || lacksNames))
            return untilCounted[row.id]
        switch (row.id) {
        case "old_builds": return `${Format.count(row.items, "project", "projects")} you haven’t touched in a month. They can be built again.`
        case "project_downloads": return `${someOf(row)} ${row.items === 1 ? "fetches" : "fetch"} them again`
        case "coding_tools":
        case "ai_models": return someOf(row)
        case "projects": return Format.count(row.items, "project", "projects")
        case "games": return row.items > 0 ? Format.count(row.items, "game", "games") : "What you installed in Steam"
        }
        return subs[row.id] ?? ""
    }
    function size(bytes: real, known: string): string {
        return known === "not_yet" ? "Counting…" : Format.bytes(bytes)
    }
    function someOf(row: var): string {
        const more = row.items > mostNamed
        const named = row.names.slice(0, more || row.names.length < 2 ? mostNamed : row.names.length)
        return more ? `${named.join(", ")} and others` : named.join(" and ")
    }
    function whyKept(row: var): string {
        const kept = Format.bytes(row.bytes - row.safe_bytes)
        const users = Array.from(row.used_by)
        if (row.id === "app_downloads")
            return `Another ${kept} stays, so you can go back after a bad update`
        if (users.length === 0)
            return `Another ${kept} is shared with things that stay`
        const names = Format.names(users, users.length)
        if (row.id === "old_builds")
            return `${names} may be in use and ${users.length === 1 ? "keeps" : "keep"} another ${kept}`
        return `${names} ${users.length === 1 ? "is open and keeps" : "are open and keep"} another ${kept}`
    }
    function whyNothing(row: var): string {
        if (row.bytes < smallestShown)
            return "Nothing left to remove"
        return row.id === "app_downloads" ? "Mars keeps these in case an update goes wrong" : nothingToFree
    }
    function inUse(row: var): string {
        const users = Array.from(row.used_by)
        if (row.id === "app_downloads")
            return users.includes("repair") ? whyFailed("needs_repair") : users.includes("locked") ? "Software installs are locked. If nothing is being installed, repair the system in the Store." : "Software is being installed right now"
        if (row.id === "compiler_cache")
            return "A build is using it right now"
        if (row.id === "old_builds")
            return `${Format.names(users, users.length)} may be in use`
        return users.length === 0 ? "" : `${Format.names(users, users.length)} ${users.length === 1 ? "is" : "are"} using it right now`
    }
    function askHeading(row: var): string {
        return `Remove the builds of ${Format.count(row.asked_names.length, "project", "projects")}?`
    }
    function askWhy(row: var): string {
        const names = Array.from(row.asked_names).slice(0, mostAskedAbout)
        const others = row.asked_names.length - names.length
        return `${names.join(", ")}${others > 0 ? ` and ${Format.count(others, "other", "others")}` : ""}. Mars can’t tell here whether you still run a program from them. They can be built again.`
    }
    function whyFailed(why: string): string {
        switch (why) {
        case "busy": return "Software is being installed right now. Try again when it’s done."
        case "needs_repair": return "An install or update was cut off and may still need them. Repair the system in the Store first."
        case "not_trusted": return "Other programs can change their folder, so Mars leaves them alone"
        }
        return "Couldn’t remove it. Try again."
    }
    function whatStayed(job: var): string {
        if (job?.state === "failed")
            return whyFailed(job.why)
        if (job?.state !== "stayed")
            return ""
        const others = job.of_others > 0 ? `${Format.count(job.of_others, "file belongs", "files belong")} to someone else and ${job.of_others === 1 ? "is" : "are"} still there` : ""
        const failed = job.failed > 0 ? `${Format.count(job.failed, "file", "files")} couldn’t be removed` : ""
        return [others, failed].filter(part => part !== "").join(", ")
    }
    function month(seconds: real): string {
        const when = new Date(seconds * 1000)
        return Qt.formatDate(when, when.getFullYear() === new Date().getFullYear() ? "MMMM" : "MMMM yyyy")
    }
    function lookSub(row: var, inside: var): string {
        if (inside.length === 0)
            return untilCounted[row.id]
        const dates = inside.map(item => item.at).sort((one, other) => one - other)
        const first = inside[0]
        if (row.id === "unused_swap")
            return inside.length === 1 ? `${first.name}, unchanged since ${Format.longDate(new Date(first.at * 1000))}` : Format.count(row.items, "file", "files")
        if (row.items === 1)
            return `${first.name}, from ${month(first.at)}`
        const months = [month(dates[0]), month(dates[dates.length - 1])]
        const from = months[0] === months[1] ? months[0] : `${months[0]} to ${months[1]}`
        return `${Format.count(row.items, "file", "files")}, from ${from}`
    }
    function insideName(item: var): string {
        return insideNames[item.id] ?? item.name
    }
    function insideSub(rowId: string, item: var): string {
        if (item.on_another_drive)
            return "On another drive, not counted here"
        if (item.id === "saves")
            return "Can hold your only save"
        if (rowId !== "games" || !item.id.startsWith("game:"))
            return ""
        if (!item.at)
            return "Never played"
        const when = new Date(item.at * 1000)
        const back = Format.daysBack(when)
        return back <= 0 ? "Played today" : back === 1 ? "Played yesterday" : `Played ${Format.longDate(when)}`
    }
    function restName(rowId: string): string {
        return restNames[rowId] ?? "Everything else"
    }
    function roughlyAgo(seconds: real): string {
        const minutes = Math.round((Date.now() / 1000 - seconds) / 60)
        const hours = Math.round(minutes / 60)
        const days = Math.round(hours / hoursOfADay)
        if (minutes < 60)
            return minutes < 2 ? "a minute ago" : `${minutes} minutes ago`
        if (hours < 2)
            return "an hour ago"
        if (hours < hoursOfADay)
            return `${hours} hours ago`
        if (days < 14)
            return days === 1 ? "yesterday" : days === 7 ? "a week ago" : `${days} days ago`
        return days < 45 ? `${Math.round(days / 7)} weeks ago` : `${Math.round(days / 30)} months ago`
    }
    function grewTitle(grew: var): string {
        return `${Format.bytes(grew.bytes)} more than ${roughlyAgo(grew.since)}`
    }
    function grewSub(grew: var, counting: bool): string {
        if (grew.rows.length === 0)
            return counting ? "Looking for what grew" : "In many small things"
        const parts = grew.rows.slice(0, mostNamed)
        const one = part => title({ id: part[0], items: 0, names: [] })
        return parts.map((part, at) => `${one(part)}${at === 0 ? " grew" : ""} by ${Format.bytes(part[1])}`).join(", ")
    }
    function heroLine(disk: var, fromBefore: bool, hasSafeRows: bool): string {
        const safe = `${disk.may_free_less ? "up to " : ""}${Format.bytes(disk.safe_bytes)}`
        if (disk.counting) {
            const soFar = disk.counted_bytes > 0 ? `Counted ${Format.bytes(disk.counted_bytes)} so far` : "Counting"
            return fromBefore && disk.counted_at ? `${soFar}. Faded numbers are from ${roughlyAgo(disk.counted_at)}.` : soFar
        }
        if (disk.low)
            return disk.safe_bytes > 0 ? `Almost full. You can free ${safe} right now.` : "Almost full. Look through the biggest things below."
        if (disk.safe_bytes > 0)
            return capital(`${safe} is safe to remove.`)
        return hasSafeRows ? "Nothing to remove right now." : "Nothing left to tidy."
    }
    function partName(kind: string): string {
        return partNames[kind] ?? partNames.other
    }
    function healthWord(health: var): string {
        return ({ good: "Good", may_be_failing: "May be failing", failing: "Failing" })[health?.state] ?? ""
    }
    function healthSub(health: var): string {
        if (health === null)
            return ""
        if (health.state !== "good")
            return "Copy what you can’t lose to another drive or online"
        const worn = health.worn === undefined ? "" : `${health.worn}% worn`
        const errors = health.errors === undefined ? "" : health.errors === 0 ? "no errors" : "no new errors"
        const line = [worn, errors].filter(part => part !== "").join(", ")
        return capital(line)
    }
}
