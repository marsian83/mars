pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var region: pageTopic.data
    readonly property bool windowsFound: region.windows_found === true || region.windows_time === true
    readonly property string waitsForSignOut: region.waits_for_sign_out ?? ""
    property var keyboardOffer: null

    function set(change: var, done: var): void {
        run("region.set", change, done)
    }
    function checkedWords(): string {
        if (region.ntp === undefined || region.ntp === null)
            return ""
        if (region.ntp_available === false)
            return "No time service is installed"
        if (!region.ntp)
            return "The clock may slowly drift"
        return region.last_check ? `Checked ${Format.since(region.last_check * 1000)}` : "Not checked yet"
    }

    listShown: region.offset !== undefined

    Topic { id: pageTopic; name: page.visible ? "region.page" : "" }
    Menu { id: askMenu }
    RowAccordion { id: accordion; box: page.scroller }

    Gap {}
    PlaceClock {
        page: page
        region: page.region
        picking: accordion.opened === zoneRow.key
        onOpened: accordion.toggle(zoneRow, zoneRow.key)
        onPicked: zoneRow.fold(false)
    }
    Header { text: "Time" }
    SettingsGroup {
        SwitchRow {
            title: "Set time automatically"
            sub: page.checkedWords()
            enabled: page.region.ntp_available === true
            key: "ntp"
            values: page.region
            act: page.set
        }
        SearchedRow {
            id: zoneRow
            page: page
            accordion: accordion
            key: "zone"
            title: "Time zone"
            sub: expanded ? "Click the map or search" : page.region.city?.country ?? ""
            value: page.region.city?.name ?? Format.zoneCity
            verb: "region.cities"
            placeholder: "Search any city, state or country"
            emptyText: "No matches. Try a bigger city nearby."
            credit: "Cities from GeoNames, CC BY 4.0"
            chosen: page.region.city?.id ?? Format.zoneCity
            rowsIn: reply => reply.cities.map(city => ({ id: city.id, title: city.name, sub: city.chosen ? city.place : `${city.place} · ${city.gap}`, offset: city.offset }))
            captionOf: city => Format.timeAt(Clock.minute, city.offset)
            changeFor: city => ({ city: city.id })
        }
        SettingsRow {
            title: "Clock"
            sub: "In the bar and on the lock screen"
            trail: Component {
                Segmented {
                    readonly property var wall: Format.wallClock(Clock.minute, page.region.offset ?? 0)
                    choices: [{ key: true, name: Format.timeOf(wall, true) }, { key: false, name: Format.timeOf(wall, false) }]
                    chosen: Format.hours24
                    act: (hours24, done) => page.set({ hours24: hours24 }, done)
                }
            }
        }
        SettingsRow {
            title: "Week starts on"
            sub: "Shows in your calendar"
            trail: Component {
                Segmented {
                    choices: [{ key: "monday", name: "Monday" }, { key: "sunday", name: "Sunday" }, { key: "saturday", name: "Saturday" }]
                    chosen: Format.weekdayNames[Format.firstWeekday]
                    act: (day, done) => page.set({ week_start: day }, done)
                }
            }
        }
        SwitchRow {
            visible: page.windowsFound
            title: "Keep the time right in Windows"
            sub: "Stores the time the way Windows expects"
            key: "windows_time"
            values: page.region
            act: page.set
        }
    }
    Header { text: "Language & Formats" }
    SettingsGroup {
        SearchedRow {
            page: page
            accordion: accordion
            key: "language"
            title: "Language"
            sub: "Other apps follow this. Mars isn’t translated yet."
            value: page.region.language?.name ?? ""
            verb: "region.languages"
            placeholder: "Search languages"
            chosen: page.region.language?.id ?? ""
            rowsIn: reply => reply.languages.map(language => ({ id: language.id, title: Format.leftToRight(language.name), sub: language.english_name ?? "" }))
            changeFor: language => ({ language: language.id })
            onApplied: reply => page.keyboardOffer = reply.keyboard ?? null
        }
        FormatsRow {
            page: page
            accordion: accordion
            region: page.region
        }
        Loader {
            id: offerBox
            readonly property KeyboardOfferRow offerRow: item as KeyboardOfferRow
            width: parent.width
            active: page.keyboardOffer !== null
            visible: offerRow !== null && offerRow.wanted
            sourceComponent: KeyboardOfferRow {
                groupItem: offerBox
                page: page
                offer: page.keyboardOffer
                onDeclined: page.keyboardOffer = null
            }
        }
        SettingsRow {
            id: logOutRow
            visible: page.waitsForSignOut !== ""
            title: `Log out to finish changing the ${page.waitsForSignOut}`
            sub: "Apps stay as they are until then"
            trail: Component {
                Button {
                    id: logOutButton
                    kind: "primary"
                    text: "Log Out"
                    onClicked: askMenu.confirm(logOutButton, "Log Out", "Log out now? Save your work first.", () => page.run("session.logout", {}, null))
                }
            }
        }
    }
}
