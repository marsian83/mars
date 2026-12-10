# The ssh key stays unlocked across terminals. The agent keychain started is in the file it
# left; keychain itself (80 ms, and --quiet: no banner) runs only when that agent or its
# key is gone, as in the first terminal after a boot.
if [[ -f ~/.ssh/id_ed25519 ]]; then
  [[ -r ~/.keychain/$HOST-sh ]] && . ~/.keychain/$HOST-sh
  ssh-add -l &>/dev/null || eval "$(keychain --eval --quiet id_ed25519)"
fi

# If you come from bash you might have to change your $PATH.
# export PATH=$HOME/bin:$HOME/.local/bin:/usr/local/bin:$PATH

# Path to your Oh My Zsh installation.
export ZSH="$HOME/.oh-my-zsh"

# Set name of the theme to load --- if set to "random", it will
# load a random theme each time Oh My Zsh is loaded, in which case,
# to know which specific one was loaded, run: echo $RANDOM_THEME
# See https://github.com/ohmyzsh/ohmyzsh/wiki/Themes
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
zstyle ':fzf-tab:complete:cd:*' fzf-preview 'ls --color $realpath'
zstyle ':completion:*' menu no

# Colours: the terminal's own 16 are the theme's (mars-theme writes them for Ghostty, and
# changes them live). The prompt, ls and what you type already draw in those; these two
# bring colours of their own unless told to use them too.
export BAT_THEME=ansi
export FZF_DEFAULT_OPTS='--color=base16'
zstyle ':fzf-tab:*' use-fzf-default-opts yes


# Set list of themes to pick from when loading at random
# Setting this variable when ZSH_THEME=random will cause zsh to load
# a theme from this variable instead of looking in $ZSH/themes/
# If set to an empty array, this variable will have no effect.
# ZSH_THEME_RANDOM_CANDIDATES=( "robbyrussell" "agnoster" )

# Uncomment the following line to use case-sensitive completion.
# CASE_SENSITIVE="true"

# Uncomment the following line to use hyphen-insensitive completion.
# Case-sensitive completion must be off. _ and - will be interchangeable.
# HYPHEN_INSENSITIVE="true"

# Uncomment one of the following lines to change the auto-update behavior
# zstyle ':omz:update' mode disabled  # disable automatic updates
# zstyle ':omz:update' mode auto      # update automatically without asking
# zstyle ':omz:update' mode reminder  # just remind me to update when it's time

# Uncomment the following line to change how often to auto-update (in days).
# zstyle ':omz:update' frequency 13

# Uncomment the following line if pasting URLs and other text is messed up.
# DISABLE_MAGIC_FUNCTIONS="true"

# Uncomment the following line to disable colors in ls.
# DISABLE_LS_COLORS="true"

# Uncomment the following line to disable auto-setting terminal title.
# DISABLE_AUTO_TITLE="true"

# Uncomment the following line to enable command auto-correction.
# ENABLE_CORRECTION="true"

# Uncomment the following line to display red dots whilst waiting for completion.
# You can also set it to another string to have that shown instead of the default red dots.
# e.g. COMPLETION_WAITING_DOTS="%F{yellow}waiting...%f"
# Caution: this setting can cause issues with multiline prompts in zsh < 5.7.1 (see #5765)
# COMPLETION_WAITING_DOTS="true"

# Uncomment the following line if you want to disable marking untracked files
# under VCS as dirty. This makes repository status check for large repositories
# much, much faster.
# DISABLE_UNTRACKED_FILES_DIRTY="true"

# Uncomment the following line if you want to change the command execution time
# stamp shown in the history command output.
# You can set one of the optional three formats:
# "mm/dd/yyyy"|"dd.mm.yyyy"|"yyyy-mm-dd"
# or set a custom format using the strftime function format specifications,
# see 'man strftime' for details.
# HIST_STAMPS="mm/dd/yyyy"

# Would you like to use another custom folder than $ZSH/custom?
# ZSH_CUSTOM=/path/to/new-custom-folder

# Which plugins would you like to load?
# Standard plugins can be found in $ZSH/plugins/
# Custom plugins may be added to $ZSH_CUSTOM/plugins/
# Example format: plugins=(rails git textmate ruby lighthouse)
# Add wisely, as too many plugins slow down shell startup.
plugins=(git zoxide fzf-tab tmux zsh-syntax-highlighting zsh-autosuggestions)
[[ "$TERM_PROGRAM" == "vscode" ]] && . "$(code --locate-shell-integration-path zsh)"

# zsh-completions only adds completion functions: on fpath before Oh My Zsh, which runs compinit
fpath+=${ZSH_CUSTOM:-${ZSH:-~/.oh-my-zsh}/custom}/plugins/zsh-completions/src

# mars-theme's zsh file: the prompt theme picked in Settings > Terminal (ZSH_THEME, so before
# Oh My Zsh) and the suggestion colour; read again before a prompt once the theme changes it
zmodload -F zsh/stat b:zstat
_mars_theme_zsh() {
  local file=${XDG_CONFIG_HOME:-$HOME/.config}/mars/theme/zsh mtime
  zstat -A mtime +mtime -- $file 2>/dev/null || return
  [[ $mtime == $_mars_theme_mtime ]] && return
  _mars_theme_mtime=$mtime
  source $file
}
_mars_theme_zsh
autoload -Uz add-zsh-hook
add-zsh-hook precmd _mars_theme_zsh

# Oh My Zsh is cloned into home (setup.sh, or mars-first-login on an installed system) and may
# not be there yet: a shell without it still completes
if [[ -r $ZSH/oh-my-zsh.sh ]]; then
  source $ZSH/oh-my-zsh.sh
else
  autoload -Uz compinit && compinit
fi

# User configuration
export PATH="${MARS_PREFIX:-/usr}/lib/mars/bin:$PATH"
# export MANPATH="/usr/local/man:$MANPATH"

# You may need to manually set your language environment
# export LANG=en_US.UTF-8

# Preferred editor for local and remote sessions
# if [[ -n $SSH_CONNECTION ]]; then
#   export EDITOR='vim'
# else
#   export EDITOR='nvim'
# fi

# Compilation flags
# export ARCHFLAGS="-arch $(uname -m)"

# Set personal aliases, overriding those provided by Oh My Zsh libs,
# plugins, and themes. Aliases can be placed here, though Oh My Zsh
# users are encouraged to define aliases within a top-level file in
# the $ZSH_CUSTOM folder, with .zsh extension. Examples:
# - $ZSH_CUSTOM/aliases.zsh
# - $ZSH_CUSTOM/macos.zsh
# For a full list of active aliases, run `alias`.
#
# Example aliases
# alias zshconfig="mate ~/.zshrc"
# alias ohmyzsh="mate ~/.oh-my-zsh"
export PATH="$HOME/.local/bin:$PATH"

#cargo
export PATH="$HOME/.cargo/bin:$PATH"

# bun completions
[ -s "$HOME/.bun/_bun" ] && source "$HOME/.bun/_bun"

# bun
export BUN_INSTALL="$HOME/.bun"
export PATH="$BUN_INSTALL/bin:$PATH"


# nvm itself loads the first time it's called (sourcing it costs ~290 ms a terminal). Its
# default node is on the PATH from the start, so node, npm and what npm installed globally
# work without it: the version alias/default names, else the newest one installed.
export NVM_DIR="$HOME/.config/nvm"
if [[ -s $NVM_DIR/nvm.sh ]]; then
  () {
    local want bins
    [[ -r $NVM_DIR/alias/default ]] && want=$(<$NVM_DIR/alias/default)
    bins=($NVM_DIR/versions/node/v${want#v}*/bin(NnOn) $NVM_DIR/versions/node/*/bin(NnOn))
    (( $#bins )) && path=($bins[1] $path)
  }
  nvm() {
    unfunction nvm
    . "$NVM_DIR/nvm.sh"
    [[ -s $NVM_DIR/bash_completion ]] && . "$NVM_DIR/bash_completion"
    nvm "$@"
  }
fi

# cre
export CRE_INSTALL="$HOME/.cre"
export PATH="$CRE_INSTALL/bin:$PATH"

# Builds (cargo, cmake, make, ninja, makepkg) run in background.slice so the desktop stays smooth
# while they work: last, so it is ahead of ~/.cargo/bin
export PATH="${MARS_PREFIX:-/usr}/lib/mars/shims:$PATH"
