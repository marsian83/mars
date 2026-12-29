# Oh My Zsh, in home. Its prompt theme until mars-theme's zsh file (below) names the one picked
export ZSH="$HOME/.oh-my-zsh"
ZSH_THEME="robbyrussell"

# History configuration
HISTSIZE=5000
SAVEHIST=$HISTSIZE
HISTFILE=~/.zsh_history
HISTDUP=erase
setopt appendhistory
setopt sharehistory
setopt hist_ignore_space
setopt hist_ignore_all_dups
setopt hist_save_no_dups
setopt hist_find_no_dups

# Completion configuration
zstyle ':completion:*' matcher-list 'm:{a-z}={A-Za-z}'
zstyle ':completion:*' list-colors "${(s.:.)LS_COLORS}"
zstyle ':fzf-tab:complete:(cd|z):*' fzf-preview 'ls --color $realpath'
zstyle ':completion:*' menu no

# Colours: the terminal's own 16 are the theme's (mars-theme writes them for Ghostty, and
# changes them live). The prompt, ls and what you type already draw in those; these two
# bring colours of their own unless told to use them too.
export BAT_THEME=ansi
export FZF_DEFAULT_OPTS='--color=base16'
zstyle ':fzf-tab:*' use-fzf-default-opts yes

plugins=(git zoxide fzf-tab zsh-syntax-highlighting zsh-autosuggestions)
[[ "$TERM_PROGRAM" == "vscode" ]] && . "$(code --locate-shell-integration-path zsh)"

# zsh-completions only adds completion functions: on fpath before Oh My Zsh, which runs compinit
fpath+=${ZSH_CUSTOM:-${ZSH:-~/.oh-my-zsh}/custom}/plugins/zsh-completions/src

# mars-theme's zsh file: the prompt theme picked in Settings > Terminal (ZSH_THEME, so before
# Oh My Zsh), the suggestion colour, and whether you get suggestions and coloured commands; read
# again before a prompt once the theme changes it
zmodload -F zsh/stat b:zstat
_mars_theme_zsh() {
  local file=${XDG_CONFIG_HOME:-$HOME/.config}/mars/theme/zsh mtime
  zstat -A mtime +mtime -- $file 2>/dev/null || return
  [[ $mtime == $_mars_theme_mtime ]] && return
  _mars_theme_mtime=$mtime
  source $file
}
_mars_theme_zsh
# The two switches, made before a prompt so they come after your own lines. Back on puts back what
# was there, and leaves alone what you switched off yourself
_mars_typing_switches() {
  if [[ $MARS_ZSH_SUGGEST != off ]]; then
    [[ -n $_mars_suggest_off ]] && unset _mars_suggest_off _ZSH_AUTOSUGGEST_DISABLED
  elif (( ! ${+_ZSH_AUTOSUGGEST_DISABLED} )); then
    typeset -g _mars_suggest_off=1 _ZSH_AUTOSUGGEST_DISABLED
  fi
  if [[ $MARS_ZSH_COLOUR == off ]]; then
    [[ $ZSH_HIGHLIGHT_MAXLENGTH != 0 ]] &&
      typeset -g _mars_colour_off=1 _mars_maxlength=$ZSH_HIGHLIGHT_MAXLENGTH ZSH_HIGHLIGHT_MAXLENGTH=0
  elif [[ -n $_mars_colour_off ]]; then
    unset _mars_colour_off ZSH_HIGHLIGHT_MAXLENGTH
    [[ -n $_mars_maxlength ]] && typeset -g ZSH_HIGHLIGHT_MAXLENGTH=$_mars_maxlength
  fi
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd _mars_theme_zsh
add-zsh-hook precmd _mars_typing_switches

# Oh My Zsh is cloned into home (setup.sh, or mars-first-login on an installed system) and may
# not be there yet: a shell without it still completes
if [[ -r $ZSH/oh-my-zsh.sh ]]; then
  source $ZSH/oh-my-zsh.sh
else
  autoload -Uz compinit && compinit
fi

# fzf's keys (Ctrl+R history, Ctrl+T file, Alt+C folder): after Oh My Zsh, which binds Ctrl+R
# itself. Not `fzf --zsh`, which would also take Tab from fzf-tab. Only with a terminal: without one
# the file prints an error
[[ -t 0 && -r /usr/share/fzf/key-bindings.zsh ]] && source /usr/share/fzf/key-bindings.zsh

# Mars's scripts, then what pip, pipx and cargo install for this account, which comes first
export PATH="${MARS_PREFIX:-/usr}/lib/mars/bin:$PATH"
export PATH="$HOME/.local/bin:$PATH"
export PATH="$HOME/.cargo/bin:$PATH"

# Builds (cargo, cmake, make, ninja, makepkg) run in background.slice so the desktop stays smooth
# while they work: last, so it is ahead of ~/.cargo/bin
export PATH="${MARS_PREFIX:-/usr}/lib/mars/shims:$PATH"

# Settings > Commands opens a terminal with a command typed for you, not run. It waits in a file
# that is read once, so nothing this terminal starts (tmux, another shell) types it again
if [[ -n $MARS_TYPED_COMMAND_FILE ]]; then
  if [[ -r $MARS_TYPED_COMMAND_FILE ]]; then
    print -rz -- "$(<$MARS_TYPED_COMMAND_FILE)"
    command rm -f -- $MARS_TYPED_COMMAND_FILE
  fi
  unset MARS_TYPED_COMMAND_FILE
fi
