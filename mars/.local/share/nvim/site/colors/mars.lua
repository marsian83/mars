-- Mars's colours, which mars-theme writes to ~/.config/mars/theme/nvim.lua. Without them this
-- is Neovim's default scheme.

local ok, c = pcall((loadfile(vim.fs.normalize("~/.config/mars/theme/nvim.lua"))))
local themed = ok and type(c) == "table"

vim.cmd.highlight("clear")
if vim.g.syntax_on then
  vim.cmd.syntax("reset")
end
for i = 0, 15 do
  vim.g["terminal_color_" .. i] = themed and c.terminal[i + 1] or nil
end
if not themed then
  vim.g.colors_name = "mars"
  return
end

local function channels(color)
  local n = tonumber(color:sub(2), 16)
  return { math.floor(n / 65536), math.floor(n / 256) % 256, n % 256 }
end

local function mix(a, share, b)
  local one, other, mixed = channels(a), channels(b), {}
  for i = 1, 3 do
    mixed[i] = math.floor(one[i] * share + other[i] * (1 - share) + 0.5)
  end
  return string.format("#%02X%02X%02X", unpack(mixed))
end

local r, g, b = unpack(channels(c.bg))
vim.o.background = 0.299 * r + 0.587 * g + 0.114 * b > 127 and "light" or "dark"
vim.g.colors_name = "mars"

c.match = mix(c.accent, 0.3, c.bg)
c.added = mix(c.green, 0.2, c.bg)
c.changed = mix(c.accent, 0.15, c.bg)
c.changed_text = mix(c.accent, 0.35, c.bg)
c.removed = mix(c.red, 0.2, c.bg)

-- the terminal's own palette, where it can't show more than 16 colours
local cterm = {
  bg_alt = 0, surface = 0, overlay = 8, fg_3 = 7, fg_bright = 15, faint = 8, comment = 8,
  red = 1, green = 2, yellow = 3, accent_alt = 4, purple = 5, accent = 6, teal = 14,
  match = 4, added = 2, changed = 4, changed_text = 5, removed = 1,
}

-- a table sets a group (colours by name), a string links it to that group
local groups = {
  Normal = { fg = "fg", bg = "bg" },
  NormalFloat = { fg = "fg", bg = "bg_alt" },
  FloatBorder = { fg = "faint", bg = "bg_alt" },
  FloatTitle = { fg = "accent", bg = "bg_alt", bold = true },
  ColorColumn = { bg = "bg_alt" },
  CursorColumn = "ColorColumn",
  CursorLine = "ColorColumn",
  CursorLineNr = { fg = "accent" },
  LineNr = { fg = "faint" },
  SignColumn = "LineNr",
  FoldColumn = "LineNr",
  Folded = { fg = "comment", bg = "bg_alt" },
  EndOfBuffer = { fg = "bg" },
  NonText = { fg = "faint" },
  Whitespace = { fg = "surface" },
  SpecialKey = "NonText",
  Conceal = "NonText",
  WinSeparator = { fg = "surface" },
  Visual = { bg = "overlay" },
  MatchParen = { bg = "overlay", bold = true },
  Search = { bg = "match" },
  CurSearch = { fg = "bg", bg = "accent" },
  IncSearch = "CurSearch",
  Substitute = { fg = "bg", bg = "red" },
  QuickFixLine = { fg = "accent", bold = true },
  Directory = { fg = "accent" },
  Title = { fg = "accent", bold = true },
  StatusLine = { fg = "fg", bg = "surface" },
  StatusLineNC = { fg = "comment", bg = "bg_alt" },
  TabLine = { fg = "comment", bg = "bg_deep" },
  TabLineFill = { bg = "bg_deep" },
  TabLineSel = { fg = "fg", bg = "bg", bold = true },
  WinBar = { fg = "fg_3", bold = true },
  WinBarNC = { fg = "comment" },
  Pmenu = { fg = "fg", bg = "bg_alt" },
  PmenuSel = { fg = "fg_bright", bg = "overlay" },
  PmenuMatch = { fg = "accent", bold = true },
  PmenuMatchSel = "PmenuMatch",
  PmenuKind = { fg = "teal", bg = "bg_alt" },
  PmenuExtra = { fg = "comment", bg = "bg_alt" },
  PmenuSbar = { bg = "bg_alt" },
  PmenuThumb = { bg = "overlay" },
  ErrorMsg = { fg = "red" },
  WarningMsg = { fg = "yellow" },
  ModeMsg = { fg = "fg_3" },
  MoreMsg = { fg = "accent" },
  Question = "MoreMsg",
  SpellBad = { sp = "red", undercurl = true },
  SpellCap = { sp = "yellow", undercurl = true },
  SpellLocal = { sp = "teal", undercurl = true },
  SpellRare = { sp = "purple", undercurl = true },

  Comment = { fg = "comment", italic = true },
  Constant = { fg = "accent_alt" },
  String = { fg = "green" },
  Number = { fg = "purple" },
  Float = "Number",
  Identifier = { fg = "fg" },
  Function = { fg = "accent" },
  Statement = { fg = "accent_alt" },
  Operator = { fg = "accent_alt" },
  PreProc = { fg = "accent_alt" },
  Type = { fg = "teal" },
  Special = { fg = "teal" },
  SpecialChar = { fg = "yellow" },
  Delimiter = { fg = "fg_bright" },
  Underlined = { fg = "accent", underline = true },
  Error = { fg = "red" },
  Todo = { fg = "yellow", bold = true },
  Added = { fg = "green" },
  Changed = { fg = "accent" },
  Removed = { fg = "red" },

  ["@variable"] = "Identifier",
  ["@variable.builtin"] = "Constant",
  ["@variable.parameter.builtin"] = "Constant",
  ["@module"] = "Type",
  ["@module.builtin"] = "Type",
  ["@constructor"] = "Type",
  ["@type.builtin"] = "Type",
  ["@attribute"] = "Type",
  ["@function.builtin"] = "Function",
  ["@punctuation.special"] = "Operator",
  ["@tag"] = "Statement",
  ["@tag.builtin"] = "Statement",
  ["@tag.attribute"] = "Type",
  ["@tag.delimiter"] = "Delimiter",
  ["@markup.raw"] = "String",
  ["@markup.quote"] = "Comment",
  ["@markup.list"] = "Operator",

  ["@lsp.type.namespace"] = "@module",
  ["@lsp.type.enumMember"] = "Constant",
  ["@lsp.type.decorator"] = "@attribute",
  ["@lsp.typemod.variable.readonly"] = "Constant",
  LspReferenceText = { bg = "surface" },
  LspReferenceRead = "LspReferenceText",
  LspReferenceWrite = "LspReferenceText",
  LspInlayHint = { fg = "comment", bg = "bg_alt" },
  LspCodeLens = "Comment",

  DiffAdd = { bg = "added" },
  DiffChange = { bg = "changed" },
  DiffDelete = { fg = "red", bg = "removed" },
  DiffText = { bg = "changed_text" },
}

for level, color in pairs({ Error = "red", Warn = "yellow", Info = "accent", Hint = "teal", Ok = "green" }) do
  groups["Diagnostic" .. level] = { fg = color }
  groups["DiagnosticUnderline" .. level] = { sp = color, undercurl = true }
end
groups.DiagnosticDeprecated = { sp = "red", strikethrough = true }
groups.DiagnosticUnnecessary = { fg = "comment" }

for group, look in pairs(groups) do
  if type(look) == "string" then
    look = { link = look }
  else
    look.ctermfg, look.ctermbg = cterm[look.fg], cterm[look.bg]
    look.fg, look.bg, look.sp = c[look.fg], c[look.bg], c[look.sp]
  end
  vim.api.nvim_set_hl(0, group, look)
end
