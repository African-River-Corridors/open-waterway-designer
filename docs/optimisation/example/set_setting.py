"""Set optimise settings that have no command-line flag, in a design file.

    python3 set_setting.py design.owd terminal_min_level_m=6.5 [name=value ...]

A design file is JSON (format 0.6). The optimise stage belongs to an option: it reads
`options[i].stages.optimise.settings` of the active option and lays the flags of `owd optimise`
over it. A name the stage does not know is refused when the stage runs.
"""
import json
import sys


def active(doc):
    """The active option of a 0.6 design file."""
    return next(o for o in doc["options"] if o["id"] == doc["active_option"])


def view(doc):
    """The run view of the active option: the shared parts with the option's laid over them, as
    `owd` reads them. A JSON pointer of numbers.json (`/stages/...`) points into this view."""
    o = active(doc)
    v = {k: x for k, x in doc.items() if k != "options"}
    v["inputs"] = {**doc.get("inputs", {}), **o.get("inputs", {})}
    v["stages"] = {**doc.get("stages", {}), **o.get("stages", {})}
    if "fits" in o:
        v["fits"] = o["fits"]
    return v


def main(argv):
    path, pairs = argv[1], argv[2:]
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    stage = active(doc).setdefault("stages", {}).setdefault("optimise", {})
    settings = stage.get("settings") or {}
    for pair in pairs:
        name, _, value = pair.partition("=")
        settings[name] = json.loads(value)
    stage["settings"] = settings
    with open(path, "w", encoding="utf-8") as f:
        json.dump(doc, f)


if __name__ == "__main__":
    main(sys.argv)
