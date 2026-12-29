pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: facts

    required property bool followed
    readonly property int othersWaitMs: 1500
    readonly property bool defaultsKnown: defaultsTopic.known
    readonly property bool loginKnown: loginTopic.known
    readonly property bool othersKnown: defaultsKnown && loginKnown && dockTopic.known
    property bool waitedForOthers: false
    readonly property bool known: installedTopic.known && (othersKnown || waitedForOthers)
    readonly property var installed: known ? installedTopic.keptList : []
    readonly property var roles: (defaultsTopic.keptData.roles ?? []).filter(role => facts.roleNames[role.role] !== undefined)
    readonly property var entries: loginTopic.keptData.entries ?? []
    readonly property bool dockShown: dockTopic.keptData.shown === true
    readonly property string pinnedNames: (dockTopic.keptData.pinned ?? []).join("\n")
    readonly property var pinned: pinnedNames.split("\n")
    readonly property var roleNames: ({ browser: "Web pages", mail: "Mail", files: "Folders", terminal: "Terminal",
        text: "Text files", images: "Images", video: "Video", music: "Music", pdf: "PDF" })
    readonly property var kindsOf: ({ browser: "web pages", text: "text files", images: "images", video: "videos",
        music: "audio files" })
    readonly property var nobody: ({ id: "", name: "", icon: null, came: "asked", mars: false, package: null, version: null,
        bytes: null, shares: [], removable: false, terminal: false, themed_browser: null, from: "hand" })
    readonly property string ownPrefix: "com.marslinux."
    readonly property int startCount: entries.filter(entry => entry.on && entry.installed).length

    readonly property var rolesOf: {
        const found = {}
        for (const role of roles) {
            if (role.app)
                found[role.app.id] = (found[role.app.id] ?? []).concat([role.role])
        }
        return found
    }
    readonly property var starting: {
        const found = {}
        for (const entry of entries) {
            if (entry.on && entry.app)
                found[entry.app] = true
        }
        return found
    }
    readonly property var listed: installed.filter(app => app.came !== "hidden" || facts.isUsed(app))
    readonly property var own: listed.filter(app => app.came === "asked" || facts.isUsed(app))
    readonly property var cameWithOthers: listed.filter(app => app.came === "with_others" && !facts.isUsed(app))
    readonly property var timesNamed: {
        const times = {}
        for (const name of listed.map(app => Format.plain(app.name)))
            times[name] = (times[name] ?? 0) + 1
        return times
    }

    function appWith(id: string): var {
        return installed.find(app => app.id === id) ?? null
    }
    function matching(sought: string): var {
        return listed.filter(app => Format.plain(app.name).includes(sought))
    }
    function dockName(app: var): string {
        return app.id.replace(/\.desktop$/, "")
    }
    function startsAtLogin(app: var): bool {
        return starting[app.id] === true
    }
    function isInDock(app: var): bool {
        return pinned.includes(dockName(app))
    }
    function isUsed(app: var): bool {
        return rolesOf[app.id] !== undefined || startsAtLogin(app) || isInDock(app)
    }
    function isOwn(app: var): bool {
        return app.id.startsWith(ownPrefix)
    }
    function rolesFor(app: var): var {
        return roles.filter(role => role.app?.id === app.id || (role.choices ?? []).some(choice => choice.id === app.id))
    }
    function elsewhereWords(role: var): string {
        const others = role.elsewhere ?? []
        if (others.length === 0 || !role.app)
            return ""
        const kind = kindsOf[role.role] ?? "files"
        return others.length === 1 ? `Some ${kind} open in ${others[0].app.name}` : `Some ${kind} open in other apps`
    }
    function themedBrowsers(): var {
        return installed.filter(app => app.themed_browser)
    }
    function sourceOf(app: var): string {
        return app.from === "package" ? `From ${app.package}` : app.from === "flatpak" ? "From Flatpak" : app.from === "web" ? "From Zen" : "Added by hand"
    }
    function opensWords(app: var): string {
        const opened = rolesOf[app.id] ?? []
        if (opened.includes("terminal"))
            return "Your terminal"
        const named = opened.map(role => role === "pdf" ? facts.roleNames[role] : facts.roleNames[role].toLowerCase())
        return named.length > 0 ? `Opens ${Format.listed(named)}` : ""
    }
    function lineOf(app: var): string {
        const opens = opensWords(app)
        const starts = !startsAtLogin(app) ? "" : opens !== "" ? "starts at login" : "Starts at login"
        const special = [opens, starts].filter(words => words !== "").join(", ")
        const source = timesNamed[Format.plain(app.name)] > 1 ? sourceOf(app) : ""
        return [source, special].filter(words => words !== "").join(" · ")
    }
    function sizeOf(app: var): string {
        return app.bytes > 0 && app.shares.length === 0 ? Format.bytes(app.bytes) : ""
    }
    function aboutWords(app: var): string {
        const others = Array.from(app.shares)
        const together = others.length > 0 ? ` with ${Format.names(others, others.length)}` : ""
        const size = app.bytes > 0 ? Format.bytes(app.bytes) + together : ""
        const facts = [app.version ? `Version ${app.version}` : "", size].filter(words => words !== "").join(", ")
        if (app.mars)
            return [facts, "Comes with Mars"].filter(words => words !== "").join(". ")
        if (app.from === "flatpak")
            return "Installed with Flatpak. Remove it there."
        if (app.from === "web")
            return "A website, in a window of its own"
        return app.from === "hand" ? "Added by hand. Delete its files to remove it." : facts
    }

    Timer {
        interval: facts.othersWaitMs
        running: facts.followed && installedTopic.known && !facts.known
        onTriggered: facts.waitedForOthers = true
    }
    KeptTopic { id: installedTopic; of: "apps.installed"; followed: facts.followed }
    KeptTopic { id: defaultsTopic; of: "handlers.defaults"; followed: facts.followed }
    KeptTopic { id: loginTopic; of: "startup.entries"; followed: facts.followed }
    KeptTopic { id: dockTopic; of: "dock"; followed: facts.followed }
}
