-- Picture-in-picture players, of any browser: a floating window in the video's own shape that
-- comes back where it was left, at the size it was left. A Wayland window can't place itself,
-- and what it asks for once it is open is ignored, so all of that is here.
--
-- A player opens in its video's shape. How big it is comes from the place kept: a wide video by
-- its width, as a share of the screen's longer side, a tall one by its height, as a share of the
-- screen's height; so one size serves every screen. Where it goes is the corner it was nearest
-- to and the gaps to it, so a player of another shape still sits in that corner. One left out in
-- the middle opens in the corner: there it would cover what someone is doing.
local PLAYER_TITLE = "Picture.?in.?[Pp]icture"
local USUAL_PLACE = { wide = 0.3, tall = 0.45, left = 0, bottom = 0, gap_x = 40, gap_y = 40 }
local MOST_OF_SCREEN = 0.9
-- further from an edge than this share of the screen is not at that edge
local BY_THE_EDGE = 0.12
-- the shapes a player takes: a video that is a thin strip still gets one that can be used
local TALLEST, WIDEST = 1 / 4, 4

-- Hyprland's number for it; a maximized window is 1
local FULL_SCREEN = 2

local state_dir = os.getenv("XDG_STATE_HOME")
if not state_dir or state_dir == "" then
    state_dir = os.getenv("HOME") .. "/.local/state"
end
local place_path = state_dir .. "/mars/picture-in-picture"

hl.window_rule({ match = { title = "(" .. PLAYER_TITLE .. ")" }, tag = "+pip" })
hl.window_rule({
    match = { tag = "pip" },
    float = true,
    pin = true,
    keep_aspect_ratio = true,
    animation = "popin 70%",
    opacity = "1 override 1 override",
})
-- a player is pinned, and a pinned window's own full screen button does nothing without this
hl.config({ binds = { allow_pin_fullscreen = true } })

local function kept_place()
    local place = {}
    for name, usual in pairs(USUAL_PLACE) do
        place[name] = usual
    end
    local file = io.open(place_path, "r")
    if not file then
        return place
    end
    for line in file:lines() do
        local name, value = line:match("^(%l[%l_]*) (%d+%.?%d*)$")
        if USUAL_PLACE[name] then
            place[name] = tonumber(value)
        end
    end
    file:close()
    return place
end

local function keep_place(place)
    local file = io.open(place_path, "w")
    if not file then
        return
    end
    for name in pairs(USUAL_PLACE) do
        file:write(("%s %.4f\n"):format(name, place[name]))
    end
    file:close()
end

local function area_of(monitor)
    if not monitor then
        return nil
    end
    local width, height = monitor.width / monitor.scale, monitor.height / monitor.scale
    if monitor.transform % 2 == 1 then
        width, height = height, width
    end
    return { x = monitor.x, y = monitor.y, width = width, height = height, longer = math.max(width, height) }
end

local function screen_of(window)
    return area_of(window.monitor)
end

local function place_of(window, screen)
    local place = kept_place()
    local size, at = window.size, window.at
    if size.x >= size.y then
        place.wide = size.x / screen.longer
    else
        place.tall = size.y / screen.height
    end
    local left, top = at.x - screen.x, at.y - screen.y
    local right, bottom = screen.width - left - size.x, screen.height - top - size.y
    place.left = left < right and 1 or 0
    place.bottom = bottom < top and 1 or 0
    place.gap_x = math.max(0, math.min(left, right))
    place.gap_y = math.max(0, math.min(top, bottom))
    return place
end

-- Where each player was put, by its address. One nobody moved leaves the place kept as it is: its
-- own numbers, rounded to the screen's pixels, would walk it away from the edge a pixel at a time.
local where_put = {}

local function was_moved(window)
    local put_at = where_put[window.address]
    return not put_at
        or math.abs(window.at.x - put_at.x) > 2
        or math.abs(window.at.y - put_at.y) > 2
        or math.abs(window.size.x - put_at.width) > 2
end

local function spot_for(shape, place, screen)
    shape = math.max(TALLEST, math.min(shape, WIDEST))
    local width, height
    if shape >= 1 then
        width = place.wide * screen.longer
        height = width / shape
    else
        height = place.tall * screen.height
        width = height * shape
    end
    local fit = math.min(1, MOST_OF_SCREEN * screen.width / width, MOST_OF_SCREEN * screen.height / height)
    width, height = math.floor(width * fit + 0.5), math.floor(height * fit + 0.5)

    local gap_x = math.min(place.gap_x, screen.width - width)
    local gap_y = math.min(place.gap_y, screen.height - height)
    local x = place.left == 1 and gap_x or screen.width - width - gap_x
    local y = place.bottom == 1 and screen.height - height - gap_y or gap_y
    return { x = math.floor(screen.x + x), y = math.floor(screen.y + y), width = width, height = height }
end

local function put(window, shape, place, screen)
    local spot = spot_for(shape, place, screen)
    where_put[window.address] = spot
    hl.dispatch(hl.dsp.window.resize({ window = window, x = spot.width, y = spot.height }))
    hl.dispatch(hl.dsp.window.move({ window = window, x = spot.x, y = spot.y }))
end

-- The place kept, and the corner when that is out in the middle
local function opening_place(screen)
    local place = kept_place()
    if place.gap_x > BY_THE_EDGE * screen.width then
        place.gap_x = USUAL_PLACE.gap_x
    end
    if place.gap_y > BY_THE_EDGE * screen.height then
        place.gap_y = USUAL_PLACE.gap_y
    end
    return place
end

-- For the browser, just before it opens a player by itself, as its tab is left. None opens over a
-- game or a film in full screen, which the browser knows by the words of this error.
--
-- That player leaves the keyboard to what someone went to. It only fades in and out, in its place
-- from the first frame: its page isn't in view, so there is nothing to grow or fly out of. Only a
-- rule is early enough for all of that. It is for the next player and no longer.
local ONLY_FADE = "popin 100%"
local by_itself = nil

-- It opens before its picture is there, so it stays unseen until the browser says that it is, or
-- for this long. Hyprland's own fade of a window is over by then, and too short to be seen as one.
local LONGEST_UNSEEN_MS = 1000
local FADE_MS, FADE_STEP_MS = 360, 12
local unseen = nil

-- Hyprland gives a window that opens the usual opacity and only then goes to its own, as a fade:
-- one that is to be unseen would show for a moment. Without animations it goes there at once.
local function stay_still(window, still)
    hl.dispatch(hl.dsp.window.set_prop({ window = window, prop = "no_anim", value = still and "1" or "unset" }))
end

local function see_through(window, share)
    -- one for the window that has the keyboard, one for every other
    for _, prop in ipairs({ "opacity", "opacity_inactive" }) do
        hl.dispatch(hl.dsp.window.set_prop({ window = window, prop = prop, value = ("%.3f"):format(share) }))
    end
end

-- address: the window itself can't be asked for it once it is closed
local function fade_in(window, address, elapsed)
    if not where_put[address] then
        return
    end
    local share = math.min(1, elapsed / FADE_MS)
    see_through(window, share * share * (3 - 2 * share))
    if share < 1 then
        hl.timer(function()
            fade_in(window, address, elapsed + FADE_STEP_MS)
        end, { timeout = FADE_STEP_MS, type = "oneshot" })
    end
end

-- For the browser, once the player it opened by itself has its picture.
function mars_picture_in_picture_has_picture()
    local opened = unseen
    unseen = nil
    if opened and where_put[opened.address] then
        stay_still(opened.window, false)
        fade_in(opened.window, opened.address, 0)
    end
end

function mars_picture_in_picture_opens_by_itself(video)
    local workspace = hl.get_active_workspace()
    if workspace and workspace.has_fullscreen and workspace.fullscreen_mode == FULL_SCREEN then
        error("something is in full screen")
    end
    local screen = area_of(hl.get_active_monitor())
    if not screen then
        return
    end
    local spot = spot_for(video.width / video.height, opening_place(screen), screen)
    if by_itself then
        by_itself.rule:set_enabled(false)
    end
    by_itself = {
        spot = spot,
        rule = hl.window_rule({
            name = "mars-player-by-itself",
            match = { tag = "pip" },
            no_initial_focus = true,
            animation = ONLY_FADE,
            opacity = "0 override 0 override",
            size = { spot.width, spot.height },
            move = { spot.x - screen.x, spot.y - screen.y },
        }),
    }
end

local function take_opened_by_itself(window)
    local opened = by_itself
    by_itself = nil
    if opened then
        -- its look is for as long as it is there
        hl.dispatch(hl.dsp.window.set_prop({ window = window, prop = "animation", value = ONLY_FADE }))
        stay_still(window, true)
        see_through(window, 0)
        opened.rule:set_enabled(false)
        local waiting = { window = window, address = window.address }
        unseen = waiting
        hl.timer(function()
            if unseen == waiting then
                mars_picture_in_picture_has_picture()
            end
        end, { timeout = LONGEST_UNSEEN_MS, type = "oneshot" })
    end
    return opened and opened.spot
end

-- by the tag of the rule above, which goes by the whole title: a page about picture-in-picture has
-- the words in its title too
local function is_player(window)
    local tags = window and window.tags or {}
    for _, tag in ipairs(type(tags) == "table" and tags or { tags }) do
        if tag:gsub("%*$", "") == "pip" then
            return window.floating
        end
    end
    return false
end

-- the shape a full screen player takes when it leaves full screen, by its address
local shape_after_full = {}

local function in_full(window)
    return (window.fullscreen or 0) ~= 0
end

hl.on("window.open", function(window)
    if not is_player(window) then
        return
    end
    local spot = take_opened_by_itself(window)
    local screen = screen_of(window)
    if spot then
        where_put[window.address] = spot
    elseif screen then
        put(window, window.size.x / window.size.y, opening_place(screen), screen)
    end
end)

hl.on("window.close", function(window)
    shape_after_full[window.address] = nil
    local screen = is_player(window) and not in_full(window) and screen_of(window)
    if screen and was_moved(window) then
        keep_place(place_of(window, screen))
    end
    where_put[window.address] = nil
end)

local function reshape(window, shape)
    local screen = screen_of(window)
    if screen then
        local place = place_of(window, screen)
        -- it is about to be put again, and then nothing tells that someone moved it
        if was_moved(window) then
            keep_place(place)
        end
        put(window, shape, place, screen)
    end
end

hl.on("window.fullscreen", function(window)
    if is_player(window) and not in_full(window) and shape_after_full[window.address] then
        reshape(window, shape_after_full[window.address])
        shape_after_full[window.address] = nil
    end
end)

-- For the browser (share/mars/browser/features/picture-in-picture.sys.mjs), when the video in a
-- player changes shape. A browser can't name its windows to Hyprland, so it says how big the
-- player is and the nearest one of its own is taken.
function mars_picture_in_picture_shape(pid, player, video)
    local nearest, off_by
    for _, window in ipairs(hl.get_windows()) do
        if window.pid == pid and is_player(window) then
            local off = math.abs(window.size.x - player.width) + math.abs(window.size.y - player.height)
            if not nearest or off < off_by then
                nearest, off_by = window, off
            end
        end
    end
    if not nearest then
        return
    end
    local shape = video.width / video.height
    if in_full(nearest) then
        shape_after_full[nearest.address] = shape
    else
        reshape(nearest, shape)
    end
end
