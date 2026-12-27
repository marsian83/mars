local read = dofile(os.getenv("MARS_HYPR_DIR") .. "/mars-settings.lua")

-- What stands in the file, and what TOML says it is.
local cases = {
    { "a switch", "value = true", true },
    { "a number", "value = 1.5", 1.5 },
    { "a text", 'value = "plain"', "plain" },
    { "an empty text", 'value = ""', "" },
    { "a comment behind a switch", "value = true # mine", true },
    { "a comment behind a number", "value = 1.5 # fast", 1.5 },
    { "a comment behind a text", 'value = "plain" # mine', "plain" },
    { "a comment right behind a switch", "value = true# mine", true },
    { "a comment right behind a number", "value = 12# mine", 12 },
    { "a comment right behind a text", 'value = "plain"# mine', "plain" },
    { "a colour", 'value = "#c1440e"', "#c1440e" },
    { "a colour with a comment", 'value = "#c1440e" # rust', "#c1440e" },
    { "a name with a # in it", 'value = "a # b"', "a # b" },
    { "a name with a # in it and a comment", 'value = "a # b" # c', "a # b" },
    { "single quotes", "value = 'plain'", "plain" },
    { "single quotes around a # with a comment", "value = '#c1440e' # rust", "#c1440e" },
    { "single quotes around a double one", "value = 'a \"b\" c' # d", 'a "b" c' },
    { "a backslash in single quotes is one", "value = 'a\\'", "a\\" },
    { "an escaped quote before a #", 'value = "a \\" # b" # c', 'a " # b' },
    { "an escaped backslash before the last quote", 'value = "a \\\\" # b"', "a \\" },
    { "a letter by its number", 'value = "caf\\u00e9 #1" # b', "café #1" },
    { "an escaped backslash is no start of a letter", 'value = "a\\\\u0041"', "a\\u0041" },
    { "a line break and a tab", 'value = "a\\n\\tb"', "a\n\tb" },
    { "three quotes", 'value = """a "b" # c""" # d', 'a "b" # c' },
    { "three single quotes", "value = '''it's # c''' # d", "it's # c" },
    { "three quotes behind one of the text's own", 'value = """a "b"""" # d', 'a "b"' },
    { "three single quotes behind one of the text's own", "value = '''a 'b'''' # d", "a 'b'" },
    { "three quotes around nothing", 'value = """"""', "" },
    { "a number in groups", "value = 1_000 # many", 1000 },
    { "a negative number", "value = -0.5", -0.5 },
    { "a comment holding a quote", 'value = true # say "hi"', true },
    { "a comment holding a quote behind a text", 'value = "plain" # say "hi"', "plain" },
    { "a comment holding one quote", "value = \"plain\" # it's", "plain" },
    { "a line that is only a comment", "# value = true", nil },
    { "a line that is only a comment, further in", '   # value = "#c1440e"', nil },
    { "a line that is only a comment above it", "# value = false\nvalue = true", true },
}

local path = os.tmpname()
local function read_from(text)
    local file = assert(io.open(path, "w"))
    file:write(text)
    file:close()
    return read("mine", path)
end

local failed = 0
local function is(name, got, wanted)
    local ok = got == wanted
    print(ok and "ok      " .. name or string.format("FAILED  %s: got %s, wanted %s", name, tostring(got), tostring(wanted)))
    failed = failed + (ok and 0 or 1)
end

for _, case in ipairs(cases) do
    is(case[1], read_from("[mine]\n" .. case[2] .. "\n").value, case[3])
end
is("a comment behind a table's name", read_from("[other]\n[mine] # here\nvalue = true\n").value, true)
is("spaces around a table's name", read_from("[ mine ]\nvalue = true\n").value, true)
is("and the table before it ends there", read_from("[mine]\n[other] # here\nvalue = true\n").value, nil)
is("and at a list of tables", read_from("[mine]\n[[other]]\nvalue = true\n").value, nil)

os.remove(path)
os.exit(failed == 0)
