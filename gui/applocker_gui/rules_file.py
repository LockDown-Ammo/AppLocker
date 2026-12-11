"""Reads applocker.conf"""
from . import locations

def load() -> list:
    """Returns [{"name": str, "wait": bool, "prompt_if": str|None}, ...]"""
    rules = []
    try:
        with open(locations.rules_path(), encoding="utf-8") as f:
            lines = f.read().splitlines()
    except OSError:
        return rules
    for line in lines:
        t = line.strip()
        if not t or t.startswith("#") or not t.startswith("app="):
            continue
        parts = t[4:].split(";")
        name = parts[0].strip().lower()
        if not name:
            continue
        rule = {"name": name, "wait": False, "prompt_if": None}
        for opt in parts[1:]:
            o = opt.strip()
            if o.lower() == "wait":
                rule["wait"] = True
            elif o.startswith("prompt_if="):
                rule["prompt_if"] = o[len("prompt_if="):]
        rules.append(rule)
    return rules
