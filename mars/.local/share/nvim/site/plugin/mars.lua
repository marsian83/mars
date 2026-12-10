-- Neovim wears Mars's colours (colors/mars.lua) when nothing else gives it any, and changes with
-- the theme while it does. `:colorscheme default`, or any other scheme, turns this off.

if vim.g.loaded_mars then
  return
end
vim.g.loaded_mars = true

local folder = vim.fs.normalize("~/.config/mars/theme")

-- Some configs colour Neovim without naming a scheme, so Normal has to be Neovim's own too.
local function untouched()
  if vim.g.colors_name then
    return false
  end
  local normal = vim.api.nvim_get_hl(0, { name = "Normal" })
  local light = vim.api.nvim_get_color_by_name("NvimLightGrey2")
  local dark = vim.api.nvim_get_color_by_name("NvimDarkGrey2")
  return (normal.fg == light and normal.bg == dark) or (normal.fg == dark and normal.bg == light)
end

local watcher
local function follow()
  if watcher then
    return
  end
  watcher = assert(vim.uv.new_fs_event())
  -- The folder, as mars-theme puts a new file in the old one's place.
  watcher:start(folder, {}, vim.schedule_wrap(function(err, file)
    if not err and file == "nvim.lua" and vim.g.colors_name == "mars" then
      vim.cmd.colorscheme("mars")
    end
  end))
end

local function start()
  local colors = vim.uv.fs_stat(folder .. "/nvim.lua")
  if colors and colors.size > 0 and untouched() then
    vim.cmd.colorscheme("mars")
  elseif vim.g.colors_name == "mars" then
    follow()
  end
end

local group = vim.api.nvim_create_augroup("mars", {})
vim.api.nvim_create_autocmd("ColorScheme", { group = group, pattern = "mars", callback = follow })
if vim.v.vim_did_enter == 1 then
  start()
else
  -- after every config and plugin has had its say; nested, so ColorScheme runs
  vim.api.nvim_create_autocmd("VimEnter", { group = group, once = true, nested = true, callback = start })
end
