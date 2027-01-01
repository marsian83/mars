local hypr_dir = os.getenv("MARS_HYPR_DIR") .. "/"
local home = os.tmpname()
os.remove(home)
assert(os.execute("mkdir -p '" .. home .. "/.config/mars/theme'"))

local real_getenv = os.getenv
os.getenv = function(name)
    return name == "HOME" and home or real_getenv(name)
end

local function theme(name)
    local file = assert(io.open(home .. "/.config/mars/theme/hypr.lua", "w"))
    file:write('return setmetatable({}, { __index = function(_, key) return "' .. name .. ' " .. key end })\n')
    file:close()
end

-- As Hyprland does, it refuses an option of a plugin that isn't loaded.
local function hyprland(options)
    hl = {
        config = function(given)
            for plugin, values in pairs(given.plugin or {}) do
                for key, value in pairs(values) do
                    local name = "plugin:" .. plugin .. ":" .. key
                    assert(options[name] ~= nil, "unknown config key " .. name)
                    options[name] = value
                end
            end
        end,
        get_config = function(name)
            return options[name]
        end,
    }
    return options
end

local function look()
    dofile(hypr_dir .. "looknfeel.lua")
end

local function same(options, expected)
    for name, value in pairs(expected) do
        assert(options[name] == value, name .. ": " .. tostring(options[name]) .. " / " .. value)
    end
end

local tests = {
    ["the plugins have the theme's colours, and new ones when it runs again"] = function()
        local options = hyprland({
            ["plugin:mars_float:accent"] = "built in",
            ["plugin:mars_float:bg"] = "built in",
            ["plugin:mars_float:fg"] = "built in",
            ["plugin:mars_hyprskeleton:bg"] = "built in",
            ["plugin:mars_hyprskeleton:fg"] = "built in",
        })
        for _, name in ipairs({ "old", "new" }) do
            theme(name)
            look()
            same(options, {
                ["plugin:mars_float:accent"] = name .. " accent",
                ["plugin:mars_float:bg"] = name .. " bg",
                ["plugin:mars_float:fg"] = name .. " fg",
                ["plugin:mars_hyprskeleton:bg"] = name .. " bg",
                ["plugin:mars_hyprskeleton:fg"] = name .. " fg",
            })
        end
    end,

    ["before the plugins are loaded it leaves them out"] = function()
        theme("old")
        local options = hyprland({})
        look()
        assert(next(options) == nil)
    end,

    ["a locked group has the borders of any other"] = function()
        theme("old")
        local group
        hyprland({})
        local config = hl.config
        hl.config = function(given)
            group = given.group or group
            config(given)
        end
        look()
        assert(group.col.border_locked_active == group.col.border_active)
        assert(group.col.border_locked_inactive == group.col.border_inactive)
    end,
}

local failures, count = {}, 0
for name, test in pairs(tests) do
    count = count + 1
    local ok, err = pcall(test)
    if not ok then
        failures[#failures + 1] = name .. ": " .. tostring(err)
    end
end
os.execute("rm -rf '" .. home .. "'")
if #failures > 0 then
    error(table.concat(failures, "\n"), 0)
end
print(count .. " checks passed")
