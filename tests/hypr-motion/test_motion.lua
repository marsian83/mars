local hypr_dir = os.getenv("MARS_HYPR_DIR") .. "/"
local home = os.tmpname()
os.remove(home)
assert(os.execute("mkdir -p '" .. home .. "/mars' '" .. home .. "/hypr'"))

local real_getenv = os.getenv
os.getenv = function(name)
    return name == "XDG_CONFIG_HOME" and home or real_getenv(name)
end

local function written(name, text)
    local path = home .. "/" .. name
    os.remove(path)
    if text then
        local file = assert(io.open(path, "w"))
        file:write(text)
        file:close()
    end
end

local function switch(on)
    written("mars/settings.toml", on and "[accessibility]\nreduce_motion = true\n" or nil)
end

-- A fresh one is what a login or a reload gives: Hyprland's Lua starts over each time.
local function hyprland()
    local told = { animations = {}, options = { ["plugin:mars_glide:reduced_motion"] = false }, reloads = 0 }
    mars_hypr_dir = hypr_dir
    mars_user_dir = home .. "/hypr/"
    mars_motion_reduced = nil
    hl = {
        curve = function() end,
        animation = function(spec)
            told.animations[spec.leaf] = string.format("%s %s %s %s", spec.enabled, spec.speed, spec.bezier, spec.style)
        end,
        config = function(options)
            for name, values in pairs(options.plugin) do
                told.options["plugin:" .. name .. ":reduced_motion"] = values.reduced_motion
            end
        end,
        get_config = function(name)
            return told.options[name]
        end,
        get_loaded_plugins = function()
            return { { name = "mars-glide" }, { name = "someone-elses" } }
        end,
        dispatch = function(what)
            assert(what == "reload")
            told.reloads = told.reloads + 1
        end,
        dsp = {
            reload_config = function()
                return "reload"
            end,
        },
    }
    told.motion_runs = function()
        dofile(hypr_dir .. "motion.lua")
    end
    return told
end

local function copy(values)
    local out = {}
    for key, value in pairs(values) do
        out[key] = value
    end
    return out
end

local function same(left, right)
    for key, value in pairs(left) do
        assert(right[key] == value, key .. ": " .. tostring(value) .. " / " .. tostring(right[key]))
    end
    for key in pairs(right) do
        assert(left[key] ~= nil, key .. ": only in the second")
    end
end

local THEIRS = 'hl.animation({ leaf = "windows", enabled = true, speed = 1, bezier = "theirs" })\n'

local tests = {
    ["off, a login sets Mars's animations and nothing else"] = function()
        switch(false)
        local told = hyprland()
        told.motion_runs()
        assert(told.animations.workspaces == "true 2.6 easeOutQuint slidefade 15%")
        assert(told.animations.windowsIn == "true 4.1 easeOutQuint popin 87%")
        assert(told.options["plugin:mars_glide:reduced_motion"] == false)
        assert(told.reloads == 0)
    end,

    ["off, running it again leaves a person's own animations alone"] = function()
        switch(false)
        local told = hyprland()
        told.motion_runs()
        told.animations.windows = "theirs"
        told.motion_runs()
        assert(told.animations.windows == "theirs")
        assert(told.reloads == 0)
    end,

    ["a theme change leaves a person's own animations alone"] = function()
        for line in io.lines(hypr_dir .. "looknfeel.lua") do
            assert(not line:match("^%s*hl%.animation"), "a theme change runs looknfeel.lua again: " .. line)
        end
    end,

    ["on, opening and closing fade in place and the rest jumps"] = function()
        switch(true)
        local told = hyprland()
        told.motion_runs()
        assert(told.animations.windowsIn:match("^true .* popin 100%%$"))
        assert(told.animations.windowsOut:match("^true .* popin 100%%$"))
        assert(told.animations.fadeIn:match("^true"))
        for _, leaf in ipairs({ "global", "windows", "workspaces", "layers", "layersIn", "layersOut" }) do
            assert(told.animations[leaf]:match("^false"), leaf)
        end
        assert(told.options["plugin:mars_glide:reduced_motion"] == true)
        assert(told.options["plugin:someone_elses:reduced_motion"] == nil)
    end,

    ["on and off again is what it was, without a reload"] = function()
        switch(false)
        local told = hyprland()
        told.motion_runs()
        local animations, options = copy(told.animations), copy(told.options)
        switch(true)
        told.motion_runs()
        switch(false)
        told.motion_runs()
        same(animations, told.animations)
        same(options, told.options)
        assert(told.reloads == 0)
    end,

    ["on wins over a person's own animations, and off reloads theirs once"] = function()
        for _, file in ipairs({ "hypr/user.lua", "hypr/hyprland.lua" }) do
            written(file, THEIRS)
            switch(true)
            local told = hyprland()
            told.motion_runs()
            assert(told.animations.windowsMove:match("^false"), file)
            assert(told.reloads == 0, file)
            switch(false)
            told.motion_runs()
            told.motion_runs()
            assert(told.reloads == 1, file)

            local after = hyprland()
            after.motion_runs()
            assert(after.reloads == 0, file)
            written(file, nil)
        end
    end,

    ["a commented line and Mars's own loader are nobody's animations"] = function()
        written("hypr/user.lua", "-- " .. THEIRS)
        written("hypr/hyprland.lua", 'local file = io.open("x")\nrequire(prefix .. "/share/mars/hypr/hyprland")\n')
        switch(true)
        local told = hyprland()
        told.motion_runs()
        assert(told.animations.windowsMove == nil)
        switch(false)
        told.motion_runs()
        assert(told.reloads == 0)
        written("hypr/user.lua", nil)
        written("hypr/hyprland.lua", nil)
    end,
}

local names = {}
for name in pairs(tests) do
    names[#names + 1] = name
end
table.sort(names)
local failed = 0
for _, name in ipairs(names) do
    local ok, err = pcall(tests[name])
    print((ok and "ok      " or "FAILED  ") .. name .. (ok and "" or "\n        " .. tostring(err)))
    failed = failed + (ok and 0 or 1)
end
os.execute("rm -r '" .. home .. "'")
os.exit(failed == 0)
