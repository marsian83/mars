-- Pop-ups of Zen: a password manager's window, a site's sign-in. They float in the middle at the
-- size the page or the add-on asked for. What tells them from its other windows is the title they
-- open with, "Pop-up 480x678" (share/mars/browser/features/floating-pop-ups.sys.mjs); the page's own
-- comes after. The size is in it because a page's pop-up opens at the browser's usual size whatever
-- it asked for: GTK asks for the one it had before.
local POP_UP = "^Pop-up( \\d+x\\d+)?$"
local ASKED = "^Pop%-up (%d+)x(%d+)$"
local MOST_OF_SCREEN = 0.9

-- Both are needed: the first size a window is given goes by its title at that moment, and the rest
-- has to last once the page's title is there.
for _, title in ipairs({ "title", "initial_title" }) do
    hl.window_rule({ match = { class = "^zen$", [title] = POP_UP }, float = true, center = true })
end

local function length_on(screen, scale, asked)
    return math.floor(math.min(tonumber(asked), MOST_OF_SCREEN * screen / scale))
end

hl.on("window.open", function(window)
    local width, height = (window.initial_title or ""):match(ASKED)
    local monitor = window.monitor
    if not width or window.class ~= "zen" or not window.floating or not monitor then
        return
    end
    local across, down = monitor.width, monitor.height
    if monitor.transform % 2 == 1 then
        across, down = down, across
    end
    width, height = length_on(across, monitor.scale, width), length_on(down, monitor.scale, height)
    local at, size = window.at, window.size
    if width == size.x and height == size.y then
        return
    end
    local x, y = at.x + (size.x - width) / 2, at.y + (size.y - height) / 2
    hl.dispatch(hl.dsp.window.resize({ window = window, x = width, y = height }))
    hl.dispatch(hl.dsp.window.move({ window = window, x = math.floor(x), y = math.floor(y) }))
end)
