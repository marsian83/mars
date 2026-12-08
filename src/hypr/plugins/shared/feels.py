# The shell's motion feels named on the command line, from feels.json, as a C++ header: a spring is SFeel FEEL_<NAME>, a number is <NAME>. Include it inside the plugin's namespace.
import json
import sys

path, names = sys.argv[1], sys.argv[2:]
feels = json.load(open(path))
lines = ["#pragma once", "struct SFeel {", "    double response;", "    double damping;", "};"]
for name in names:
    if name in feels["springs"]:
        spring = feels["springs"][name]
        lines.append(f"inline constexpr SFeel FEEL_{name} = {{{spring['response']}, {spring['damping']}}};")
    elif name in feels["numbers"]:
        lines.append(f"inline constexpr double {name} = {feels['numbers'][name]};")
    else:
        sys.exit(f"feels.py: {name} is neither a spring nor a number in {path}")
print("\n".join(lines))
