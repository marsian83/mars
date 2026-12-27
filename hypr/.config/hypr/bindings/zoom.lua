-- The keys that zoom the screen the pointer is on: settings.toml [accessibility] zoom_keys. While
-- that is off they aren't bound, so apps get them. mars-core runs this again after a change
-- (hyprctl eval). They work on the lock screen too: it is zoomed like everything else, and someone
-- who locked while zoomed has to be able to zoom out.
-- The steps are mars-zoom's (src/hypr/plugins/mars-zoom), which knows how far a pinch zoomed the
-- screen. Where it isn't loaded they count from the option, which only the keys change, for every
-- screen, and a held key steps as fast as it repeats.
local STEP, MOST, COUNTS_AS_ONE = 1.25, 10, 1.1
local steps = {
    ["in"] = function(level) return math.min(level * STEP, MOST) end,
    out = function(level)
        local next = level / STEP
        return next < COUNTS_AS_ONE and 1 or next
    end,
    off = function() return 1 end,
}

local function zoom(way)
    return function()
        if hl.plugin.mars_zoom and hl.plugin.mars_zoom.zoom then
            hl.plugin.mars_zoom.zoom(way)
        else
            hl.config({ cursor = { zoom_factor = steps[way](hl.get_config("cursor.zoom_factor")) } })
        end
    end
end

-- by position, as the workspace keys: code:21 is Plus, 20 is Minus, 19 is 0; then the number pad's
local keys = {
    { id = "screen.zoom-in", way = "in", demo = "zoom-in", keys = { "SUPER + CTRL + code:21", "SUPER + CTRL + code:86" }, description = "Zoom in" },
    { id = "screen.zoom-out", way = "out", demo = "zoom-out", keys = { "SUPER + CTRL + code:20", "SUPER + CTRL + code:82" }, description = "Zoom out" },
    { id = "screen.zoom-off", way = "off", demo = "zoom-off", keys = { "SUPER + CTRL + code:19", "SUPER + CTRL + code:90" }, description = "Back to normal size" },
}

local on = dofile(mars_hypr_dir .. "mars-settings.lua")("accessibility").zoom_keys == true
if on then
    mars_bind_group("Zoom")
elseif mars_zoom_keys_bound then
    zoom("off")() -- or the screen stays zoomed with no key left to undo it
end
mars_zoom_keys_bound = on
for _, key in ipairs(keys) do
    if on then
        hl.bind(key.keys, zoom(key.way),
            { id = key.id, description = key.description, demo = key.demo, repeating = key.way ~= "off", locked = true })
    else
        mars_bind_forget(key.id)
    end
end
