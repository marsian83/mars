local hypr_dir = os.getenv("MARS_HYPR_DIR") .. "/"
local home = os.tmpname()
os.remove(home)
assert(os.execute("mkdir -p '" .. home .. "/mars'"))

local real_getenv = os.getenv
os.getenv = function(name)
    return name == "XDG_CONFIG_HOME" and home or real_getenv(name)
end

local function switch(on)
    local file = assert(io.open(home .. "/mars/settings.toml", "w"))
    file:write(on and "[accessibility]\nzoom_keys = true\n" or "")
    file:close()
end

-- A fresh one is what a login or a reload gives: Hyprland's Lua starts over each time.
local function hyprland(with_plugin)
    local now = { bound = {}, level = 1, asked = {} }
    mars_hypr_dir = hypr_dir
    mars_zoom_keys_bound, mars_bind_unwrapped, mars_gesture_unwrapped = nil, nil, nil
    hl = {
        plugin = {},
        bind = function(keys, action, opts)
            assert(not now.bound[keys], keys .. " is bound twice")
            now.bound[keys] = { action = action, opts = opts }
            return { remove = function() now.bound[keys] = nil end }
        end,
        gesture = function() end,
        config = function(options) now.level = options.cursor.zoom_factor end,
        get_config = function(name)
            assert(name == "cursor.zoom_factor")
            return now.level
        end,
    }
    if with_plugin then
        hl.plugin.mars_zoom = { zoom = function(way) now.asked[#now.asked + 1] = way end }
    end
    dofile(hypr_dir .. "shortcuts.lua")
    now.runs = function() dofile(hypr_dir .. "bindings/zoom.lua") end
    now.press = function(keys) assert(now.bound[keys], keys .. " isn't bound").action() end
    return now
end

local function count(values)
    local total = 0
    for _ in pairs(values) do total = total + 1 end
    return total
end

local PLUS, MINUS, ZERO = "SUPER + CTRL + code:21", "SUPER + CTRL + code:20", "SUPER + CTRL + code:19"
local PAD_ZERO = "SUPER + CTRL + code:90"
local tests = {}

function tests.off_binds_nothing_and_zooms_nothing()
    switch(false)
    local now = hyprland(true)
    now.runs()
    assert(count(now.bound) == 0)
    assert(#now.asked == 0)
end

function tests.on_binds_six_keys_that_also_work_while_locked()
    switch(true)
    local now = hyprland(true)
    now.runs()
    assert(count(now.bound) == 6)
    for keys, bind in pairs(now.bound) do
        assert(bind.opts.locked, keys)
        assert(bind.opts.repeating == (keys ~= ZERO and keys ~= PAD_ZERO), keys)
    end
    now.press(PLUS)
    now.press(MINUS)
    now.press(ZERO)
    assert(table.concat(now.asked, " ") == "in out off")
end

function tests.run_again_while_on_binds_no_key_twice()
    switch(true)
    local now = hyprland(true)
    now.runs()
    now.runs()
    assert(count(now.bound) == 6)
    assert(#now.asked == 0)
end

function tests.turned_off_gives_the_keys_back_and_ends_the_zoom()
    switch(true)
    local now = hyprland(true)
    now.runs()
    now.press(PLUS)
    switch(false)
    now.runs()
    assert(count(now.bound) == 0)
    assert(table.concat(now.asked, " ") == "in off")
    now.runs()
    assert(#now.asked == 2, "a second time leaves a pinch alone")
end

function tests.without_the_plugin_the_keys_change_the_option()
    switch(true)
    local now = hyprland(false)
    now.runs()
    now.press(PLUS)
    assert(now.level == 1.25)
    now.press(MINUS)
    assert(now.level == 1)
    now.press(MINUS)
    assert(now.level == 1)
    for _ = 1, 20 do now.press(PLUS) end
    assert(now.level == 10)
    local out = 0
    while now.level > 1 do
        now.press(MINUS)
        out = out + 1
    end
    assert(now.level == 1 and out == 10, out)
    now.press(PLUS)
    now.press(ZERO)
    assert(now.level == 1)
end

local failed = 0
for name, test in pairs(tests) do
    local ok, problem = pcall(test)
    print((ok and "ok   " or "FAIL ") .. name:gsub("_", " ") .. (ok and "" or ": " .. tostring(problem)))
    failed = failed + (ok and 0 or 1)
end
os.execute("rm -r '" .. home .. "'")
os.exit(failed == 0)
