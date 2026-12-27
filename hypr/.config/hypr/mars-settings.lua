-- Reads one table of ~/.config/mars/settings.toml (per machine, written by mars-core for the
-- Settings app), or of another TOML file given as path, such as the glass presets Mars ships.
-- Only flat `key = value` lines: booleans, numbers and texts in any of TOML's quotes, with or without
-- a comment behind. mars-core reads the same file with a full TOML reader, and this one has to agree
-- with it: tests/hypr-settings/run.
local ESCAPED = { b = "\b", t = "\t", n = "\n", f = "\f", r = "\r", e = "\27", ['"'] = '"', ["\\"] = "\\" }

local function unescaped(text)
    return (text:gsub("\\(.)(%x*)", function(letter, hex)
        local digits = letter == "u" and 4 or letter == "U" and 8 or letter == "x" and 2
        if digits and #hex >= digits then
            return utf8.char(tonumber(hex:sub(1, digits), 16)) .. hex:sub(digits + 1)
        end
        return (ESCAPED[letter] or "\\" .. letter) .. hex
    end))
end

-- the text up to the first of these quotes that no backslash stands before; quotes more than the
-- closing ones belong to the text
local function up_to(quotes, raw)
    local from = #quotes + 1
    while true do
        local quote, backslash = raw:find(quotes, from, true), raw:find("\\", from, true)
        if not quote then
            return nil
        end
        if not backslash or quote < backslash then
            local behind = raw:match('^"+()', quote)
            return unescaped(raw:sub(#quotes + 1, behind - #quotes - 1))
        end
        from = backslash + 2
    end
end

local function value(raw)
    if raw:sub(1, 3) == '"""' then
        return up_to('"""', raw)
    end
    if raw:sub(1, 3) == "'''" then
        return raw:match("^'''(.-'*)'''")
    end
    if raw:sub(1, 1) == '"' then
        return up_to('"', raw)
    end
    if raw:sub(1, 1) == "'" then
        return raw:match("^'([^']*)'")
    end
    local bare = raw:match("^[^#%s]*")
    if bare == "true" or bare == "false" then
        return bare == "true"
    end
    return tonumber((bare:gsub("(%w)_", "%1")))
end

return function(table_name, path)
    local config = os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")
    local values = {}
    local file = io.open(path or (config .. "/mars/settings.toml"))
    if not file then
        return values
    end
    local current
    for line in file:lines() do
        current = line:match("^%s*%[%s*([^%[%]]-)%s*%]%s*$") or line:match("^%s*%[%s*([^%[%]]-)%s*%]%s*#")
            or not line:match("^%s*%[%[") and current
        local key, raw = line:match("^%s*([%w_]+)%s*=%s*(.*)$")
        if key and current == table_name then
            values[key] = value(raw)
        end
    end
    file:close()
    return values
end
