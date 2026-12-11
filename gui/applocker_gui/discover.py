''' Fetching installed apps
'''
import os
import winreg

APP_PATHS = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"
UNINSTALL = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
WINDIR = os.environ.get("SystemRoot", r"C:\Windows").lower()


def _subkeys(root, path, view):
    try:
        with winreg.OpenKey(root, path, 0, winreg.KEY_READ | view) as k:
            i = 0
            while True:
                try:
                    yield winreg.EnumKey(k, i)
                except OSError:
                    return
                i += 1
    except OSError:
        return


def _value(root, path, name, view):
    try:
        with winreg.OpenKey(root, path, 0, winreg.KEY_READ | view) as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def _clean_exe(p):
    if not isinstance(p, str):
        return None
    p = os.path.expandvars(p.strip())
    if p.startswith('"'):
        p = p[1:].split('"')[0]
    p = p.split(",")[0].strip().strip('"')
    if p.lower().endswith(".exe") and os.path.isfile(p):
        return p
    return None

def discover():    
    """Finds launchable programs => registry 'App Paths' and 'Uninstall' DisplayIcon entries.
    Returns [{"name": "Display Name", "exe": "chrome.exe", "path": "C:\\...\\chrome.exe"}, ...]"""
    found = {}
    views = (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY)

    for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        for view in views:
            for sub in _subkeys(root, APP_PATHS, view):
                if not sub.lower().endswith(".exe"):
                    continue
                exe = _clean_exe(_value(root, APP_PATHS + "\\" + sub, None, view))
                if exe:
                    found.setdefault(sub.lower(), {"name": sub[:-4], "exe": sub.lower(), "path": exe})

            for sub in _subkeys(root, UNINSTALL, view):
                key = UNINSTALL + "\\" + sub
                title = _value(root, key, "DisplayName", view)
                exe = _clean_exe(_value(root, key, "DisplayIcon", view))
                if title and exe:
                    base = os.path.basename(exe).lower()
                    found[base] = {"name": str(title), "exe": base, "path": exe}

    apps = [a for a in found.values() if not a["path"].lower().startswith(WINDIR)]
    apps.sort(key=lambda a: a["name"].lower())
    return apps
