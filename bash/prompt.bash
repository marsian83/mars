[[ " ${BASH_SOURCE[*]:1} " != *" ${BASH_SOURCE[0]} "* ]] || return 0

_mars_prompt_command='_mars_status=$?; [ ! -r "${MARS_PREFIX:-/usr}/share/mars/bash/prompt.bash" ] || . "${MARS_PREFIX:-/usr}/share/mars/bash/prompt.bash" && :'
_mars_prompt_git_limit=0.3
_mars_prompt_slow_for=60

_mars_prompt_leave_status() { return "$1"; }

_mars_prompt_pick() {
  local off='\[\e[0m\]' bold='\[\e[1m\]' green='\[\e[32m\]' blue='\[\e[34m\]' cyan='\[\e[36m\]' grey='\[\e[90m\]'
  local mark='\[\e[${_mars_prompt_mark}m\]' git='${_mars_prompt_git}'
  local file=${XDG_CONFIG_HOME:-$HOME/.config}/mars/theme/bash lead=$1
  _mars_prompt_id=
  shopt -q promptvars && [[ -r $file ]] && read -r _mars_prompt_id <"$file"
  case $_mars_prompt_id in
    arrow) PS1="$lead$bold$mark➜$off  $bold$cyan\W$off$git " ;;
    chevron) PS1="$lead$blue\w$off$git $mark❯$off " ;;
    stacked) PS1="\n$lead$blue\w$off$git\n$mark❯$off " ;;
    frame) PS1="╭─$lead$bold$green\u@\h$off $bold$blue\w$off$git\n╰─$mark\\\$$off " ;;
    blocks) PS1="$lead"'\[\e[4${_mars_prompt_ground};30m\] \w '"$git " ;;
    quiet) PS1="$lead$grey\W$off $mark\\\$$off " ;;
  esac
}

_mars_prompt_git_says() {
  GIT_NO_LAZY_FETCH=1 timeout "$_mars_prompt_git_limit" \
    git --no-optional-locks -c core.fsmonitor=false "$@" 2>/dev/null </dev/null
}

_mars_prompt_only_branch() {
  _mars_prompt_branch=$(_mars_prompt_git_says symbolic-ref --short -q HEAD || _mars_prompt_git_says rev-parse --short HEAD)
}

_mars_prompt_is_slow() {
  local folder
  ((${#_mars_prompt_slow[@]})) || return 1
  folder=$(pwd -P 2>/dev/null)
  until [[ -e $folder/.git || -z $folder ]]; do folder=${folder%/*}; done
  ((EPOCHSECONDS - ${_mars_prompt_slow[${folder:-/}]:-0} < _mars_prompt_slow_for))
}

_mars_prompt_ask_git() {
  local said root
  _mars_prompt_branch='' _mars_prompt_changed=''
  if _mars_prompt_is_slow; then
    _mars_prompt_only_branch
    return
  fi
  said=$(_mars_prompt_git_says status --porcelain --branch --no-ahead-behind --no-renames --ignore-submodules=dirty)
  case $? in
    0) ;;
    124)
      root=$(_mars_prompt_git_says rev-parse --show-toplevel) || return
      _mars_prompt_slow[$root]=$EPOCHSECONDS
      _mars_prompt_only_branch
      return ;;
    *) return ;;
  esac
  [[ $said == *$'\n'* ]] && _mars_prompt_changed=1
  said=${said%%$'\n'*}
  case $said in
    '## HEAD (no branch)') _mars_prompt_only_branch ;;
    *) said=${said#'## '} said=${said#'No commits yet on '} _mars_prompt_branch=${said%%...*} ;;
  esac
}

_mars_prompt_colour() { printf -v "$1" '\001\e[%sm\002' "$2"; }

_mars_prompt_show_git() {
  local off yellow purple grey blue red into out
  local branch=${_mars_prompt_branch//[[:cntrl:]]/} changed=$_mars_prompt_changed ground=2
  _mars_prompt_git=''
  _mars_prompt_colour off 0
  if [[ $_mars_prompt_id == blocks ]]; then
    if [[ $branch ]]; then
      [[ $changed ]] && ground=3
      _mars_prompt_colour into "3$_mars_prompt_ground;4$ground"
      _mars_prompt_colour out "0;3$ground"
      _mars_prompt_colour blue 30
      _mars_prompt_git=$into$'\ue0b0'$blue$' \ue0a0 '$branch${changed:+ ●}" $out"$'\ue0b0'$off
    else
      _mars_prompt_colour out "0;3$_mars_prompt_ground"
      _mars_prompt_git=$out$'\ue0b0'$off
    fi
    return
  fi
  [[ $branch ]] || return 0
  _mars_prompt_colour yellow 33
  case $_mars_prompt_id in
    arrow)
      _mars_prompt_colour blue '1;34'
      _mars_prompt_colour red 31
      _mars_prompt_git=" ${blue}git:($red$branch$blue)$off${changed:+ $yellow✗}$off" ;;
    chevron)
      _mars_prompt_colour purple 35
      _mars_prompt_git=" $purple$branch${changed:+$yellow*}$off" ;;
    stacked)
      _mars_prompt_colour grey 90
      _mars_prompt_git="  $grey$branch${changed:+*}$off" ;;
    frame) _mars_prompt_git=" $yellow‹$branch${changed:+*}›$off" ;;
  esac
}

_mars_prompt_take_others() {
  local entry known others=()
  _mars_prompt_taken=
  [[ ${PROMPT_COMMAND@a} == *a* ]] || return 0
  for entry in "${PROMPT_COMMAND[@]}"; do
    for known in "${_mars_prompt_others[@]}"; do [[ $known == "$entry" ]] && _mars_prompt_taken+=$entry$'\n' && continue 2; done
    case $entry in
      "$_mars_prompt_command") ;;
      'printf "\033]0;%s@%s:%s\007" '* | 'printf "\033_%s@%s:%s\033\\" '* | '__ghostty_hook 2>/dev/null') others+=("$entry") _mars_prompt_taken+=$entry$'\n' ;;
      *) return 0 ;;
    esac
  done
  _mars_prompt_others+=("${others[@]}")
  unset PROMPT_COMMAND
  export PROMPT_COMMAND=$_mars_prompt_command
}

_mars_prompt_draw() {
  local stock lead
  for stock in '[\u@\h \W]\$ ' '\s-\v\$ '; do
    lead=${PS1%"$stock"}
    [[ $PS1 == *"$stock" && $lead == ?('('*') ') ]] && _mars_prompt_pick "$lead"
  done
  [[ $PS1 == *'${_mars_prompt_'* ]] || return 0
  _mars_prompt_mark=32 _mars_prompt_ground=4
  (($1 == 0)) || _mars_prompt_mark=31 _mars_prompt_ground=1
  if [[ $PS1 == *'${_mars_prompt_git}'* ]]; then
    _mars_prompt_ask_git
    _mars_prompt_show_git
  fi
  _mars_prompt_take_others
}

if [[ -z ${_mars_prompt_ready-} ]]; then
  declare -gA _mars_prompt_slow=()
  declare -ga _mars_prompt_others=()
  _mars_prompt_ready=1
fi
_mars_prompt_taken=
_mars_prompt_draw "$_mars_status"
for _mars_prompt_other in "${_mars_prompt_others[@]}"; do
  [[ $_mars_prompt_taken != *"$_mars_prompt_other"* ]] || continue
  _mars_prompt_leave_status "$_mars_status"
  eval "$_mars_prompt_other"
done
_mars_prompt_leave_status "$_mars_status"
