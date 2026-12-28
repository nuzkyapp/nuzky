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


def linked(file):
    lines = subprocess.run(["otool", "-L", file], check=True, capture_output=True, text=True).stdout.splitlines()[1:]
    return [re.sub(r" \(compatibility.*", "", line).strip() for line in lines]


def rpaths(file):
    text = subprocess.run(["otool", "-l", file], check=True, capture_output=True, text=True).stdout
    return re.findall(r"cmd LC_RPATH\n.*\n\s+path (.*) \(offset", text)


def change(file, *flags):
    subprocess.run(["install_name_tool", *flags, file], check=True, stderr=subprocess.DEVNULL)


done = set()
while pending:
    file = pending.pop()
    if file in done:
        continue
    done.add(file)
    file.chmod(0o755)
    beside = origin.get(file)
    for name in linked(file):
        if name.startswith(("/usr/lib/", "/System/")) or pathlib.Path(name).name == file.name:
            continue
        target = folder / pathlib.Path(name).name
        if not target.exists():
            places = [pathlib.Path(name)] if name.startswith("/") else []
            tail = name.split("/", 1)[1]
            places += [pathlib.Path(p) / tail for p in rpaths(file) if p.startswith("/")]
            if beside:
                places.append(beside / tail)
            found = next((p for p in places if p.exists()), None)
            if not found:
                sys.exit(f"{file.name} links {name}, which is nowhere")
            shutil.copy(found.resolve(), target)
            origin[target] = found.parent
        pending.append(target)
        change(file, "-change", name, f"@loader_path/{target.name}")
    change(file, "-id", f"@rpath/{file.name}")
    for path in rpaths(file):
        change(file, "-delete_rpath", path)
