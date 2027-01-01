pragma ComponentBehavior: Bound
import QtQuick

WallpaperTiles {
    id: grid

    required property var pictures
    required property string front
    required property string shippedScheme
    required property bool shippedChosen
    required property bool shippedRecoloured
    required property int shownCount
    required property list<string> colours
    required property var recolours
    required property list<string> favourites
    required property var savingUrls
    required property var savedUrls
    required property real defaultStrength
    required property string current
    required property InFlight pictureTry
    required property ScrollBox box
    signal picked(var picture)
    signal shippedPicked()
    signal favourited(var picture, bool on)
    signal saveAsked(var picture)

    readonly property bool leadAhead: shippedScheme !== "" && pictures.length > 0 && pictures[0]?.origin === front
    readonly property var rest: leadAhead ? pictures.slice(1) : pictures
    readonly property bool unreached: thumbs.unreached

    component PictureTile: WallpaperTile {
        id: tile
        required property string pictureUrl
        required property var picture
        AskWhenNear {
            id: thumb
            box: grid.box
            item: tile
            ahead: Tokens.wallpaperSeenAhead
            from: thumbs
            args: ({ url: tile.pictureUrl })
        }
        onLostChanged: if (lost) thumb.lost()
        onReadyChanged: if (ready) thumb.loaded()
        width: grid.tileWidth
        height: grid.tileHeight
        source: Tokens.fileUrl(thumb.reply?.path)
        colours: grid.colours
        recolour: grid.recolours(picture)
        favourable: true
        favourite: grid.favourites.indexOf(pictureUrl) >= 0
        onFavourited: on => grid.favourited(picture, on)
        savable: true
        saving: grid.savingUrls[pictureUrl] === true
        saved: grid.savedUrls[pictureUrl] === true
        onSaveAsked: grid.saveAsked(picture)
        strength: grid.defaultStrength
        name: picture.name
        chosen: picture.origin === grid.current
        busy: grid.pictureTry.runsFor(pictureUrl)
        onPicked: grid.picked(picture)
    }

    function askAgain(): void {
        thumbs.askAgain()
    }
    function fill(): void {
        const end = Math.min(shownCount, rest.length)
        for (let i = shown.count; i < end; ++i)
            shown.append({ pictureUrl: rest[i].url, picture: rest[i] })
    }
    function refill(): void {
        shown.clear()
        fill()
    }
    onRestChanged: refill()
    onShownCountChanged: shownCount < shown.count ? refill() : fill()

    ListModel { id: shown }
    CoreReplies { id: thumbs; verb: "wallpaper.thumb" }

    Loader {
        active: grid.leadAhead
        visible: active
        width: grid.tileWidth
        height: grid.tileHeight
        sourceComponent: PictureTile {
            pictureUrl: grid.pictures[0]?.url ?? ""
            picture: grid.pictures[0]
        }
    }

    Loader {
        active: grid.shippedScheme !== ""
        visible: active
        width: grid.tileWidth
        height: grid.tileHeight
        sourceComponent: WallpaperTile {
            id: shippedTile
            AskWhenNear {
                id: shippedThumb
                box: grid.box
                item: shippedTile
                ahead: Tokens.wallpaperSeenAhead
                from: thumbs
                args: ({ scheme: grid.shippedScheme })
            }
            onLostChanged: if (lost) shippedThumb.lost()
            onReadyChanged: if (ready) shippedThumb.loaded()
            source: Tokens.fileUrl(shippedThumb.reply?.path)
            colours: grid.colours
            recolour: grid.shippedRecoloured
            strength: grid.defaultStrength
            name: "Default"
            chosen: grid.shippedChosen
            busy: grid.pictureTry.runsFor("shipped")
            onPicked: grid.shippedPicked()
        }
    }

    Repeater {
        model: shown
        PictureTile {}
    }
}
