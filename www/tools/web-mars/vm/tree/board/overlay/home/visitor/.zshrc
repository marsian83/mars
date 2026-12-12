autoload -U colors && colors
setopt prompt_subst appendhistory hist_ignore_all_dups interactive_comments
HISTSIZE=5000
SAVEHIST=5000
HISTFILE=~/.zsh_history
bindkey -e
bindkey '^[[H' beginning-of-line
bindkey '^[[F' end-of-line
bindkey '^[[3~' delete-char
bindkey '^[[1;5C' forward-word
bindkey '^[[1;5D' backward-word
autoload -Uz compinit 2>/dev/null && compinit -C -d /tmp/.zcompdump 2>/dev/null
export TERM=xterm-256color LANG=C.UTF-8 EDITOR=nano PAGER=less
alias ls='ls --color=auto'
alias ll='ls -lh'
alias la='ls -A'
alias grep='grep --color=auto'
alias neofetch=fastfetch
PROMPT='%(?:%{$fg_bold[green]%}➜ :%{$fg_bold[red]%}➜ ) %{$fg[cyan]%}%c%{$reset_color%} '
