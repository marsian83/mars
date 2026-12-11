# qml/calendar

Core reads the calendars and
makes every line that depends on the clock (`calendar`, `calendar.list`,
`calendar.events/FROM/TO` for the 42 days on screen, refreshed each second while it shows).

- `gridDays` is `calendar.Calendar().monthdatescalendar`: Monday first, run on to six weeks.
- A month grid's cell is 47 px: min-height 40 plus 3 above and 4 below.
- Removing a calendar or cancelling a timer takes two clicks on its x; the first arms it for 3 s.
- Keys: arrows a day or a week, Page Up and Down a month, Home today, Escape on the Calendars
  page goes back.
- `open calendar LINK` (what a `webcal:` link runs): the Calendars page opens with a link that
  passes `linkOf` in the field, whether the panel was closed, open on another page or on that
  page already (the link replaces what was typed). A link that fails `linkOf` is ignored and the
  panel opens as usual. The field isn't focused, so no key press adds it: only the Add button
  or Enter after the user focuses the field does.
