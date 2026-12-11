"""Thin wrapper around AppLockerElevator.exe. 
Builds a request and runs the elevator"""
import json
import os
import shutil
import subprocess
import tempfile

from . import locations

MESSAGES = {
    0: "Done.",
    1: "Cancelled, or the password was wrong.",
    2: "The request was rejected as invalid (for example a protected system program).",
    3: "AppLocker could not read or write its storage.",
    4: "Applied, but some entries could not be set.",
    20: "Administrator permission was declined.",
    21: "AppLocker is not installed in Program Files.",
    64: "Internal usage error.",
}


def describe(code: int) -> str:
    return MESSAGES.get(code, "Finished with code %d." % code)


def _run(*args: str) -> int:
    exe = locations.elevator_path()
    if not os.path.isfile(exe):
        return 21
    return subprocess.run([exe, *args], check=False).returncode


def apply(apps: list) -> int:
    """apps: [{"name": "chrome.exe", "wait": False, "prompt_if": None}, ...]
    Replaces the whole locked app list."""
    tmp = tempfile.mkdtemp(prefix="applocker_")
    try:
        path = os.path.join(tmp, "request.json")
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"apps": apps}, f)
        return _run("apply", path)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def set_master_password() -> int:
    return _run("set-password")


def set_app_password(name: str) -> int:
    return _run("set-app-password", name)


def clear_app_password(name: str) -> int:
    return _run("clear-app-password", name)


def remove_all() -> int:
    return _run("remove-all")
