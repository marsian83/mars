pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: section

    required property var scheme
    required property list<string> recolourCollections
    required property list<string> colours
    required property var wallpaper
    required property InFlight pictureTry
    required property ScrollBox box
    required property var run
    required property var runFor
    signal chosen(var picture)

    readonly property list<string> schemeCollections: scheme ? (scheme.wallpapers ?? []) : []
    readonly property string schemeId: scheme ? scheme.id : ""
    readonly property var shipped: wallpaper.shipped?.scheme === schemeId ? wallpaper.shipped : null
    readonly property bool madeFor: schemeCollections.length > 0 || shipped !== null
    readonly property bool shippedShown: tab === "made" && shipped !== null
    readonly property string currentOrigin: wallpaper.origin ?? ""
    readonly property var kept: wallpaper.yours ?? []
    property var favouriteOverrides: ({})
    property var savingUrls: ({})
    property var savedUrls: ({})
    property var favouredRows: ({})
    readonly property var savedFavouriteRows: (wallpaper.favourites ?? {})[schemeId] ?? []
    readonly property list<string> savedFavourites: savedFavouriteRows.map(favourite => favourite.url)
    readonly property list<string> favourites: favouriteOverrides[schemeId] ?? savedFavourites
    readonly property var currentFavourite: savedFavouriteRows.find(row => row.origin === currentOrigin) ?? null
    readonly property bool madeLoading: schemeCollections.some(repo => catalogs.replyOf({ repo: repo }) === undefined && catalogs.failureOf({ repo: repo }) === "")
    readonly property bool currentMadeFor: currentFavourite !== null ? (currentFavourite.made_for ?? []).includes(schemeId)
        : schemeCollections.some(repo => (catalogs.replyOf({ repo: repo })?.pictures ?? []).some(picture => picture.origin === currentOrigin))
    readonly property string tabInEffect: shipped?.shown === true ? "made"
        : currentOrigin.startsWith("file:") ? "mine"
        : currentOrigin === "" ? (madeFor ? "made" : "any")
        : madeFor && (currentMadeFor || currentFavourite === null && madeLoading) ? "made"
        : currentFavourite !== null ? "fav"
        : "any"
    property var held: null
    readonly property string ruledTab: held ? held.tab : tabInEffect
    readonly property string front: held ? held.front : currentOrigin
    property string pickedTab
    readonly property string tab: offers(pickedTab) ? pickedTab : offers(ruledTab) ? ruledTab : madeFor ? "made" : "any"
    readonly property list<string> collections: tab === "made" ? schemeCollections : tab === "any" ? recolourCollections : []
    readonly property var tabs: (madeFor ? [{ key: "made", name: scheme ? `Made for ${scheme.name}` : "Made for" }] : [])
        .concat(favourites.length ? [{ key: "fav", name: "Favourites" }] : [])
        .concat([{ key: "any", name: "Recoloured" }, { key: "mine", name: "Your pictures" }])
    property int shownCount: Tokens.wallpaperPage
    property string editing
    readonly property bool coreConnected: Core.connected
    readonly property bool loading: collections.some(repo => catalogs.replyOf({ repo: repo }) === undefined && catalogs.failureOf({ repo: repo }) === "")
    readonly property var recolourWhen: wallpaper.recolours ?? ({})
    readonly property real defaultStrength: wallpaper.default_strength ?? Tokens.recolourStrength
    readonly property var tabPictures: tab === "fav" ? favourites.map(url => savedFavouriteRows.find(row => row.url === url) ?? favouredRows[url])
        : collections.reduce((all, repo) => all.concat(catalogs.replyOf({ repo: repo })?.pictures ?? []), [])
            .filter(picture => !shippedShown || picture.origin !== shipped.origin)
    readonly property var pictures: frontFirst(tabPictures, picture => picture?.origin === front)
    readonly property var keptShown: frontFirst(kept, picture => "file:" + picture.path === front)
    readonly property bool collectionsUnreached: collections.some(repo => catalogs.isUnreached({ repo: repo }))
    readonly property string fetchError: collections.filter(repo => !catalogs.isUnreached({ repo: repo })).map(repo => catalogs.failureOf({ repo: repo })).filter(error => error !== "")[0] ?? ""

    readonly property bool unreached: catalogs.unreached || grid.unreached

    function askAgain(): void {
        catalogs.askAgain()
        grid.askAgain()
    }
    function offers(key: string): bool {
        return key === "made" ? madeFor : key === "fav" ? favourites.length > 0 : key === "any" || key === "mine"
    }
    function frontFirst(list: var, isFront: var): var {
        const at = front === "" ? -1 : list.findIndex(isFront)
        return at <= 0 ? list : [list[at]].concat(list.slice(0, at), list.slice(at + 1))
    }
    function hold(): void {
        if (!held)
            held = { tab: tab, front: front }
    }
    function fetch(): void {
        for (const repo of new Set([...collections, ...schemeCollections]))
            catalogs.ask({ repo: repo })
    }
    function nearEnd(): void {
        if (tab !== "mine" && shownCount < pictures.length)
            shownCount += Tokens.wallpaperPage
    }
    function recolours(picture: var): bool {
        return picture.made_for.includes(schemeId) ? recolourWhen.made_for_scheme === true : recolourWhen.other === true
    }
    function choose(picture: var): void {
        hold()
        chosen(picture)
    }
    function favour(picture: var, on: bool): void {
        hold()
        const scheme = schemeId
        const list = favourites.filter(url => url !== picture.url).concat(on ? [picture.url] : [])
        if (on)
            favouredRows = Object.assign({}, favouredRows, { [picture.url]: picture })
        favouriteOverrides = Object.assign({}, favouriteOverrides, { [scheme]: list })
        run("wallpaper.favourite", { scheme: scheme, url: picture.url, on: on }, () => {
            if (section.favouriteOverrides[scheme] === list)
                section.favouriteOverrides = Object.assign({}, section.favouriteOverrides, { [scheme]: undefined })
        })
    }

    function save(picture: var): void {
        const url = picture.url
        savingUrls = Object.assign({}, savingUrls, { [url]: true })
        run("wallpaper.save", { url: url }, ok => {
            section.savingUrls = Object.assign({}, section.savingUrls, { [url]: undefined })
            if (ok)
                section.savedUrls = Object.assign({}, section.savedUrls, { [url]: true })
        })
    }

    onSchemeIdChanged: {
        held = null
        if (pickedTab !== "mine")
            pickedTab = ""
    }
    onTabChanged: shownCount = Tokens.wallpaperPage
    onCollectionsChanged: {
        shownCount = Tokens.wallpaperPage
        fetch()
    }
    onSchemeCollectionsChanged: fetch()
    Component.onCompleted: fetch()
    onCoreConnectedChanged: if (coreConnected) fetch()

    CoreReplies { id: catalogs; verb: "wallpaper.catalog" }

    Item {
        id: tabsRow
        width: section.width
        height: choice.height + Tokens.settingsCardPad
        Segmented {
            id: choice
            Accessible.name: "Wallpapers"
            x: Tokens.settingsCardPad
            y: Tokens.settingsCardPad
            width: Math.min(implicitWidth, tabsRow.width - 2 * Tokens.settingsCardPad)
            choices: section.tabs
            chosen: section.tab
            onPicked: key => {
                section.hold()
                section.pickedTab = key
                section.editing = ""
            }
        }
    }

    WallpaperGrid {
        id: grid
        x: Tokens.settingsCardPad
        width: section.width - 2 * Tokens.settingsCardPad
        visible: section.tab !== "mine" && (section.pictures.length > 0 || section.shippedShown)
        pictures: section.pictures
        front: section.front
        shippedScheme: section.shippedShown ? section.schemeId : ""
        shippedChosen: section.shipped !== null && (section.shipped.shown === true || section.shipped.origin === section.currentOrigin)
        shippedRecoloured: section.shipped !== null && section.recolours(section.shipped)
        shownCount: section.shownCount
        colours: section.colours
        recolours: section.recolours
        favourites: section.favourites
        savingUrls: section.savingUrls
        savedUrls: section.savedUrls
        defaultStrength: section.defaultStrength
        current: section.currentOrigin
        pictureTry: section.pictureTry
        box: section.box
        onPicked: picture => section.choose({ url: picture.url })
        onShippedPicked: section.choose({ shipped: true })
        onFavourited: (picture, on) => section.favour(picture, on)
        onSaveAsked: picture => section.save(picture)
    }

    Column {
        width: section.width
        visible: section.tab !== "mine" && section.tab !== "fav" && section.pictures.length === 0
            && (section.loading || !section.collectionsUnreached || section.fetchError !== "")
            && (!section.shippedShown || section.loading || section.fetchError !== "")
        topPadding: Tokens.settingsCardPad
        bottomPadding: Tokens.settingsCardPad
        spacing: Tokens.fieldGap
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: waiting.shown
            spinning: visible
            Pending { id: waiting; active: section.loading }
        }
        Txt {
            width: parent.width
            visible: !section.loading
            horizontalAlignment: Text.AlignHCenter
            role: section.fetchError !== "" ? "danger" : "strong"
            wrapMode: Text.Wrap
            text: section.fetchError !== "" ? section.fetchError
                : section.tab === "made" && section.scheme ? `Nothing made for ${section.scheme.name} yet` : "No pictures"
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: !section.loading && section.tab === "made" && section.fetchError === ""
            kind: "primary"
            text: "Show recoloured"
            onClicked: {
                section.hold()
                section.pickedTab = "any"
            }
        }
    }

    YoursBody {
        width: section.width
        run: section.run
        box: section.box
        visible: section.tab === "mine"
        kept: section.keptShown
        steady: section.held !== null
        current: section.currentOrigin
        colours: section.colours
        recolour: section.recolourWhen.other === true
        defaultStrength: section.defaultStrength
        schemeName: section.scheme ? section.scheme.name : ""
        editing: section.editing
        pictureTry: section.pictureTry
        onOpened: path => {
            section.hold()
            section.editing = path
        }
        onCancelled: section.editing = ""
        onUsed: (path, strength) => {
            section.editing = ""
            section.choose({ path: path, strength: strength })
        }
        onPicked: path => section.choose({ path: path })
    }
}
