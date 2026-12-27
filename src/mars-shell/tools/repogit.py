import os
import subprocess


def git(folder, *args):
    env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    try:
        return subprocess.run(["git", "-C", str(folder), *args], check=True, capture_output=True, env=env).stdout
    except subprocess.CalledProcessError as error:
        error.add_note(error.stderr.decode(errors="replace").strip())
        raise
