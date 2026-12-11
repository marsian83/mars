# mars-dictate

Hold-to-talk dictation: speech to text, a light cleanup pass, and the result typed into the
focused field. The shell draws the pill and the Dictation window; this daemon does the work.

## Words

**Dictation**:
One hold of the key: what was said, from key down to key up, worked on as it goes and typed.
Double-tapping the key makes it Hands-free.
_Avoid_: recording, voice typing, session (a session is the code's object for one dictation)

**Hands-free**:
Dictation started by double-tapping the key, or by a tap where the Copilot key can't be held
(its firmware sends the press and the release at once): it keeps listening until the next press
types what was said or Esc drops it. The pill reads "Hands-free · press to finish".
_Avoid_: toggle mode, continuous

**Pill**:
The small indicator the shell shows while dictating: its level, the words in progress, and
messages such as a learned word with Undo. The `pill` setting turns it off.
_Avoid_: HUD, overlay, OSD (a plain OSD is only the fallback notification)

**Unit** (of speech):
One stretch of speech between pauses, transcribed and cleaned on its own while the user is
still talking, so only the last one is left when the key comes up. A correction or a list
item is joined to the unit before it.
_Avoid_: chunk, segment, sentence (a unit may be several joined sentences); a systemd unit

**Preedit**:
The underlined text a field shows before it is committed; the sentence in progress appears
there while the user talks, in fields that take input-method text (typed by hypr's mars-caret
program).
_Avoid_: live text, draft, preview

**Cleanup**:
Fillers removed, spoken corrections applied ("30 GB, sorry, 20 GB") and spoken lists made
lists. Simple cases go by rule; the small model only sees a unit that still has a correction
or a list.
_Avoid_: post-processing, rewrite, polish (cleanup never rewrites for style)

**Word list**:
The words the recognizer keeps getting wrong for this person and what they meant: "Judie"
becomes "Judy". Learned from a fix made right after a dictation, or added by hand. Shown in
the window as "Your Words".
_Avoid_: dictionary, vocabulary, custom words

**Learned word**:
A word added to the word list by the daemon after seeing a fix (a short change to something
that sounds alike), announced on the pill with Undo. A changed mind is never learned.
_Avoid_: correction (a correction is something said, handled by cleanup)

**Correction**:
Something the person says to change what they just said ("No, sorry, six").
_Avoid_: fix (a fix is typed afterwards, in the field)

**Snippet**:
A short phrase that, said alone as a whole sentence, types a saved text instead ("my email").
Inside a longer sentence it is just words.
_Avoid_: macro, shortcut, template, expansion

**Command word**:
A spoken punctuation or line-break word ("comma", "new line") that is treated as a command only
where it can't be prose ("a new line" is not one).
_Avoid_: voice command (it never controls the computer), keyword

**Lowering**:
Turning other apps' sound down while the key is held, so the microphone doesn't hear it. The
setting reads "Lower other sound": On speakers (the default), Always or Never. Headphones
don't need it.
_Avoid_: ducking, muting

**History**:
The last 7 days of what was typed, kept on this laptop only, with the app it went into.
_Avoid_: log, transcript archive

**Hearing**:
The daemon's service to other programs, seen by a person as synced lyrics: the words in a
recording and when each was said or sung (mars-shell's synced lyrics use it; "hear" in
Lowering is the microphone's, a different use). It uses the dictation's own speech to text.
_Avoid_: transcribing for others, lyric sync (that is the shell's use of it)

**GPU support**:
Intel's compute runtime and the OpenCL loader, which let the models run on a Gen12-or-newer
Intel graphics chip instead of the processor. Not part of a Mars install; the Dictation window
offers Install, then sets it up (one compile for the GPU), or says it couldn't, with Try Again.
_Avoid_: GPU acceleration, GPU runtime (the code's name for the packages' state)
