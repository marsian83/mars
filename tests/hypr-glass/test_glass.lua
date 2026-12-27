local hypr_dir = os.getenv("MARS_HYPR_DIR") .. "/"
local home = os.tmpname()
os.remove(home)
assert(os.execute("mkdir -p '" .. home .. "/mars'"))

local real_getenv = os.getenv
os.getenv = function(name)
    return name == "XDG_CONFIG_HOME" and home or real_getenv(name)
end

local function settings(text)
    local file = assert(io.open(home .. "/mars/settings.toml", "w"))
    file:write(text)
    file:close()
end

local function lines_of(value, name, lines)
    if type(value) ~= "table" then
        table.insert(lines, name .. " = " .. tostring(value))
        return
    end
    for key, inner in pairs(value) do
        lines_of(inner, name .. "." .. tostring(key), lines)
    end
end

-- All that one run of the file asks of Hyprland, as one sorted text.
local plugins = { { name = "mars-glass" }, { name = "mars-float" }, { name = "mars-press" }, { name = "mars-fling2snap" } }
local function asked_with(text)
    settings(text)
    local lines = {}
    mars_hypr_dir = hypr_dir
    hl = {
        config = function(options)
            lines_of(options, "config", lines)
        end,
        window_rule = function(rule)
            lines_of(rule, "rule " .. rule.name, lines)
        end,
        get_loaded_plugins = function()
            return plugins
        end,
    }
    dofile(hypr_dir .. "window-choices.lua")
    table.sort(lines)
    return table.concat(lines, "\n")
end

local checked = 0
local function same(name, got, expected)
    checked = checked + 1
    if got ~= expected then
        error(name .. "\n--- got\n" .. got .. "\n--- expected\n" .. expected, 0)
    end
end

local REDUCED = "[accessibility]\nreduce_transparency = true\n"
local ROOMY = 'spacing = "roomy"\nsolid_apps = "mpv"\n'
local solid = asked_with("[windows]\n" .. ROOMY .. 'glass = "solid"\npanel_glass = "solid"\n')
local frosted = asked_with("[windows]\n" .. ROOMY)
assert(solid ~= frosted)
assert(solid:find("active_opacity = 1.0", 1, true) and solid:find("blur.enabled = false", 1, true), solid)

local own = {
    ["nothing chosen"] = "",
    frosted = 'glass = "frosted"\nglass_focused = 93\nglass_others = 84\nglass_blur = 90\n',
    ["clear, the panels following"] = 'glass = "clear"\npanel_glass = "follow"\npanel_ground = 10\npanel_edge = 80\n',
    ["own numbers"] = 'glass = "custom"\nglass_focused = 61\nglass_others = 47\nglass_blur = 33\nglass_darken = 20\n'
        .. 'glass_bend = 70\nglass_rim = true\npanel_glass = "custom"\npanel_ground = 25\npanel_darken = 9\n'
        .. "panel_bend = 40\npanel_rim = true\npanel_edge = 55\n",
}
for name, chosen in pairs(own) do
    local table_of_windows = "[windows]\n" .. ROOMY .. chosen
    local before = asked_with(table_of_windows)
    same(name .. ": on is Solid, the rest as chosen", asked_with(table_of_windows .. REDUCED), solid)
    same(name .. ": the order of the tables is no matter", asked_with(REDUCED .. table_of_windows), solid)
    same(name .. ": off again is as before", asked_with(table_of_windows .. "[accessibility]\n"), before)
end
for _, value in ipairs({ "false", '"true"', "1" }) do
    same("only true turns it on: " .. value, asked_with("[windows]\n" .. ROOMY .. "[accessibility]\nreduce_transparency = " .. value .. "\n"), frosted)
end

local function line_with(name, text)
    return text:match("[^\n]*" .. name .. "[^\n]*") or "none"
end
local reduced = asked_with(REDUCED)
assert(type(mars_solid_again) == "function")
local decoration = {}
hl.config = function(options)
    lines_of(options, "config", decoration)
end
mars_solid_again()
table.sort(decoration)
for _, line in ipairs(decoration) do
    assert(reduced:find(line, 1, true), line)
end
same("the opacity is set again over user.lua's", line_with("active_opacity", table.concat(decoration, "\n")), line_with("active_opacity", solid))
asked_with("")
same("off, nothing is set again", tostring(mars_solid_again), "nil")

plugins = { { name = "mars-hyprskeleton" } }
same("the launch card is left alone while it is off", line_with("glass_alpha", asked_with("")), "none")
same("it is solid while on", line_with("glass_alpha", asked_with(REDUCED)), "config.plugin.mars_hyprskeleton.glass_alpha = 1")
same("it is glass again after", line_with("glass_alpha", asked_with("")), "config.plugin.mars_hyprskeleton.glass_alpha = 0.85")
same("and left alone from then on", line_with("glass_alpha", asked_with("")), "none")

os.execute("rm -rf '" .. home .. "'")
print(checked .. " checks passed")
