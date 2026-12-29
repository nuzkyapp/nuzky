"""Copies the libraries a program of ours links, and those they link, beside each other: bundle.py <folder> <library in the
folder> [libraries it opens at run time]. In the end nothing names a file outside of the folder and the system."""
import pathlib
import re
import shutil
import subprocess
import sys

folder = pathlib.Path(sys.argv[1])
pending = [folder / sys.argv[2]]
for opened in sys.argv[3:]:
    source = pathlib.Path(opened)
    shutil.copy(source.resolve(), folder / source.name)
    pending.append(folder / source.name)
origin = {pending[0]: None}


def names(file):
    """What the library links, and the folders it looks in."""
    text = subprocess.run(["otool", "-l", file], check=True, capture_output=True, text=True).stdout
    links = re.findall(r"cmd LC_(?:LOAD|LOAD_WEAK|REEXPORT)_DYLIB\n.*\n\s+name (.*) \(offset", text)
    return links, re.findall(r"cmd LC_RPATH\n.*\n\s+path (.*) \(offset", text)


done = set()
while pending:
    file = pending.pop()
    if file in done:
        continue
    done.add(file)
    file.chmod(0o755)
    beside = origin.get(file)
    links, rpaths = names(file)
    flags = ["-id", f"@rpath/{file.name}"]
    for name in links:
        if name.startswith(("/usr/lib/", "/System/")) or pathlib.Path(name).name == file.name:
            continue
        target = folder / pathlib.Path(name).name
        if not target.exists():
            places = [pathlib.Path(name)] if name.startswith("/") else []
            tail = name.split("/", 1)[1]
            places += [pathlib.Path(p) / tail for p in rpaths if p.startswith("/")]
            if beside:
                places.append(beside / tail)
            found = next((p for p in places if p.exists()), None)
            if not found:
                sys.exit(f"{file.name} links {name}, which is nowhere")
            shutil.copy(found.resolve(), target)
            origin[target] = found.parent
        pending.append(target)
        flags += ["-change", name, f"@loader_path/{target.name}"]
    for path in rpaths:
        flags += ["-delete_rpath", path]
    # Once for each library, as it writes the whole file anew.
    subprocess.run(["install_name_tool", *flags, file], check=True, stderr=subprocess.DEVNULL)
