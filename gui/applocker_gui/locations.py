"""Where AppLocker is installed. The GUI lives in <install dir>\\gui\\ when packaged."""
import os
import sys


def install_dir() -> str:
    if getattr(sys, "frozen", False):
        # <install>\gui\AppLockerGUI.exe  ->  <install>
        return os.path.dirname(os.path.dirname(sys.executable))
    # Development: point APPLOCKER_DIR at a folder with the built exes (e.g. target\debug)
    return os.environ.get("APPLOCKER_DIR", r"C:\Program Files\AppLocker")


def elevator_path() -> str:
    return os.path.join(install_dir(), "AppLockerElevator.exe")


def rules_path() -> str:
    return os.path.join(install_dir(), "applocker.conf")
