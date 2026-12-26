pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page
    titled: false

    required property var theme
    required property bool trying
    required property var schemes
    required property string schemeId
    required property var scheme
    required property list<string> recolourCollections

    readonly property var wallpaper: wallpaperTopic.data

    readonly property string accentRole: theme.accent === "accent" ? "" : (theme.accent ?? "")
    readonly property list<string> defaultAccents: ["accent_alt", "accent_dim", "teal", "green", "yellow", "orange", "red", "purple"]
    readonly property var accents: !scheme ? [] : scheme.accents?.length ? scheme.accents
        : defaultAccents.map(role => ({ role: role, colour: scheme.colors[role], name: role.replace("_", " ") }))
    readonly property var activeAccent: accentRole === "" ? null
        : accents.find(dot => dot.role === accentRole) ?? accents.find(dot => dot.colour === scheme.colors[accentRole])
    readonly property real strength: wallpaper.strength ?? Tokens.recolourStrength
    readonly property list<string> colours: theme.palette ?? []
    readonly property string depthModel: depthTopic.data.model ?? ""
    readonly property bool parallaxOn: depthModel !== "" && depthModel !== "off"
    readonly property string effectsSummary: [
        (wallpaper.darken ?? 0) > 0 ? `Darken ${wallpaper.darken}%` : "",
        (wallpaper.blur ?? 0) > 0 ? `Blur ${wallpaper.blur}%` : "",
        page.parallaxOn ? "Parallax" : ""
    ].filter(part => part !== "").join(" · ") || "Off"
    readonly property bool shownRecoloured: wallpaper.busy === true && wallpaper.recolour === true && wallpaper.follow !== false

    function tryScheme(id: string): void {
        const name = schemes.find(entry => entry.id === id)?.name ?? id
        schemePick.choose(id, (scheme, done) => page.run("theme.try", { scheme: scheme, wallpaper: true }, (ok, reply) => {
            done(ok, reply)
            if (reply.wallpaper === "unavailable")
                page.showFailure("theme.try", `Wallpapers for ${name} are unavailable right now`)
        }))
    }
    function tryAccent(role: string): void {
        accentPick.choose(role, (accent, done) => page.run("theme.try", { accent: accent }, done))
    }
    function tryPicture(picture: var): void {
        const key = picture.url ?? picture.path ?? (picture.shipped ? "shipped" : "")
        tryingPicture.run(key, done => page.run("wallpaper.try", picture, done))
    }

    HeldPick { id: schemePick; inEffect: page.schemeId }
    HeldPick { id: accentPick; inEffect: page.activeAccent?.role ?? page.accentRole }
    InFlight { id: tryingPicture }
    Topic { id: wallpaperTopic; name: "wallpaper" }
    Topic { id: depthTopic; name: "depth" }
    preparingTrial: profiles.preparingTrial
    aside: Menu { id: appearanceMenu }

    head: PreviewSection {
        id: preview
        width: parent.width
        previewHeight: Math.round(page.height * Tokens.previewShare)
        title: page.title
        glyph: page.glyph
        scheme: page.scheme
        accentName: page.activeAccent?.name ?? page.accentRole.replace("_", " ")
        renderedColors: page.theme.colors ?? ({})
        colours: page.colours
        wallpaper: page.wallpaper
        recolour: page.shownRecoloured
        strength: page.strength
        comparing: page.trying
        savedTheme: page.theme.saved ?? null
        savedWallpaper: page.wallpaper.saved ?? null
        savedScheme: page.schemes.find(entry => entry.id === page.theme.saved?.scheme) ?? null
    }

    reach: Tokens.wallpaperReach
    onEndReached: wallpapers.nearEnd()
    unreached: wallpapers.unreached
    onAskedAgain: wallpapers.askAgain()

    Gap { height: Tokens.groupGap }
    Header { text: "Colour scheme"; first: true }
    SchemeSection {
        schemes: page.schemes
        pick: schemePick
        onPicked: id => page.tryScheme(id)
    }
    Gap { wide: false }
    AccentRow {
        visible: page.scheme !== null
        offered: page.accents
        pick: accentPick
        onPicked: role => page.tryAccent(role)
    }
    Gap { wide: false }
    SchemeSchedule {
        menu: appearanceMenu
        schemes: page.schemes
        trying: page.trying
        runFor: page.runFor
    }
    Gap { wide: false }
    SettingsGroup {
        SettingsRow {
            title: "Profiles"
            sub: "Save, try and share your favourite looks"
            chevron: true
            clickable: true
            onClicked: page.enter("profiles")
        }
    }

    Header { text: "Wallpaper"; above: Tokens.groupGap }
    SettingsGroup {
        SettingsRow {
            title: "Wallpaper effects"
            value: page.effectsSummary
            chevron: true
            clickable: true
            onClicked: page.enter("effects")
        }
    }
    Gap { wide: false }
    WallpaperSection {
        id: wallpapers
        scheme: page.scheme
        recolourCollections: page.recolourCollections
        colours: page.colours
        wallpaper: page.wallpaper
        pictureTry: tryingPicture
        box: page.scroller
        run: page.run
        runFor: page.runFor
        onChosen: picture => page.tryPicture(picture)
    }

    subpages: [
        WallpaperEffectsPage {
            wallpaper: page.wallpaper
            depthModel: page.depthModel
            parallaxOn: page.parallaxOn
            scheme: page.scheme
            colours: page.colours
            recolour: page.shownRecoloured
            strength: page.strength
            runFor: page.runFor
        },
        ThemeProfilesPage {
            id: profiles
            trying: page.trying
            schemes: page.schemes
            menu: appearanceMenu
            runFor: page.runFor
        }
    ]
}
