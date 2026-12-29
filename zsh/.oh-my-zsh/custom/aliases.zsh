# learn: Files: List what’s in a folder
#   ls          This folder
#   ls FOLDER   Another folder
#   ls -a       Hidden files too
#   search: dir files
#   runs: eza, a newer ls
#   sample: ls
#   prints: Permissions Size User  Date Modified Name
#   prints: drwxr-xr-x     - alice 12 Dec 18:20  [blue Documents]
#   prints: drwxr-xr-x     - alice 24 Dec 09:14  [blue Pictures]
#   prints: .rw-r--r--  1.2M alice 20 Dec 11:02  budget.ods
#   prints: .rw-r--r--  4.0k alice 25 Dec 08:31  notes.txt
alias ls='eza -lh --group-directories-first --icons=auto'

# learn: Files: Go to a folder
#   cd FOLDER   Part of its name is enough once you’ve been there
#   cd ..       Up one folder
#   cd          Back to your home folder
#   runs: zoxide, which remembers where you’ve been
#   sample: cd pic
#   ends-in: Pictures
alias cd='z'

# learn: Files: Read a text file
#   cat FILE   With colours and line numbers
#   runs: bat, a newer cat
#   sample: cat notes.txt
#   prints: [dim ───────┬──────────────────────────────]
#   prints: [dim        │] File: notes.txt
#   prints: [dim ───────┼──────────────────────────────]
#   prints: [dim    1   │] Milk, bread, coffee
#   prints: [dim    2   │] Call Bob about Friday
#   prints: [dim ───────┴──────────────────────────────]
alias cat='bat'

# learn: Files: Edit a text file
#   micro FILE   Ctrl+S saves and Ctrl+Q closes
#   program: micro
#   search: nano vim editor
#   sample: micro notes.txt
#   prints: Milk, bread, coffee
#   prints: Call Bob about Friday
#   prints:
#   prints: [dim Ctrl+S saves, Ctrl+Q closes]

# learn: Files: Open a file or link in its app
#   open FILE   A picture opens in the viewer, a song in the player
#   open .      This folder, in Files
#   open LINK   A web page, in your browser
#   runs: xdg-open
#   sample: open budget.ods
alias open='xdg-open'

alias update=mars-update

# learn: This computer: Show this computer’s details
#   fetch   With the logo turning beside it
#   program: fetch
#   search: neofetch fastfetch specs
#   sample: fetch
#   prints: [blue OS]      Mars
#   prints: [blue Kernel]  7.3.8-zen1
#   prints: [blue Memory]  9.1 GB of 32 GB

# learn: This computer: See what keeps the computer busy
#   btop   Q closes it. Settings › Activity shows this too
#   program: btop
#   search: top htop processes memory
#   sample: btop
#   prints: [blue cpu]  ▂▃▂▅▇▅▃▂▂▃  18%
#   prints: [blue mem]  ▅▅▅▅▅▅▅▅▅▅  41%

alias gctm='mars-helper-git-date-commit'

# learn-keys:
#   Tab            Finish the word, or pick from a list
#   →              Accept the grey suggestion
#   ↑              Bring back what you typed before
#   Ctrl+R         Search everything you’ve typed before
#   Ctrl+T         Find a file and add its name to the line
#   Alt+C          Find a folder and go to it
#   Ctrl+C         Stop what’s running
#   Ctrl+Shift+C   Copy the selected text
#   Ctrl+Shift+V   Paste
