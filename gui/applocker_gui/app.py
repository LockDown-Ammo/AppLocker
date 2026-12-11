import os
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

from . import discover, elevator_client as ec, rules_file


class App(ttk.Frame):
    def __init__(self, master):
        super().__init__(master, padding=10)
        self.pack(fill="both", expand=True)
        self.installed = []
        self.locked = rules_file.load()
        self.search = tk.StringVar()
        self.var_wait = tk.BooleanVar(value=False)
        self.var_prompt = tk.StringVar()
        self.status = tk.StringVar(value="Ready.")
        self._build()
        self.refresh_installed()
        self.refresh_locked()

    # Layout
    def _build(self):
        self.columnconfigure(0, weight=1)
        self.columnconfigure(1, weight=1)
        self.rowconfigure(0, weight=1)

        left = ttk.LabelFrame(self, text="Installed programs", padding=8)
        left.grid(row=0, column=0, sticky="nsew", padx=(0, 6))
        left.rowconfigure(1, weight=1)
        left.columnconfigure(0, weight=1)
        ent = ttk.Entry(left, textvariable=self.search)
        ent.grid(row=0, column=0, sticky="ew", pady=(0, 6))
        ent.bind("<KeyRelease>", lambda e: self.populate_installed())
        self.tv_inst = ttk.Treeview(left, columns=("exe",), show="tree headings", selectmode="extended")
        self.tv_inst.heading("#0", text="Name")
        self.tv_inst.heading("exe", text="Executable")
        self.tv_inst.column("#0", width=260)
        self.tv_inst.column("exe", width=140)
        self.tv_inst.grid(row=1, column=0, sticky="nsew")
        self.tv_inst.bind("<Double-1>", lambda e: self.add_selected())
        sb = ttk.Scrollbar(left, command=self.tv_inst.yview)
        sb.grid(row=1, column=1, sticky="ns")
        self.tv_inst.configure(yscrollcommand=sb.set)
        row = ttk.Frame(left)
        row.grid(row=2, column=0, columnspan=2, sticky="ew", pady=(6, 0))
        ttk.Button(row, text="Lock selected  \u2192", command=self.add_selected).pack(side="left")
        ttk.Button(row, text="Browse for .exe\u2026", command=self.browse).pack(side="left", padx=6)
        ttk.Button(row, text="Rescan", command=self.refresh_installed).pack(side="right")

        right = ttk.LabelFrame(self, text="Locked programs", padding=8)
        right.grid(row=0, column=1, sticky="nsew", padx=(6, 0))
        right.rowconfigure(0, weight=1)
        right.columnconfigure(0, weight=1)
        self.tv_lock = ttk.Treeview(right, columns=("wait", "prompt"), show="tree headings", selectmode="browse")
        self.tv_lock.heading("#0", text="Program")
        self.tv_lock.heading("wait", text="Wait")
        self.tv_lock.heading("prompt", text="Prompt only if")
        self.tv_lock.column("#0", width=170)
        self.tv_lock.column("wait", width=50, anchor="center")
        self.tv_lock.column("prompt", width=170)
        self.tv_lock.grid(row=0, column=0, sticky="nsew")
        self.tv_lock.bind("<<TreeviewSelect>>", lambda e: self.on_select_locked())

        ed = ttk.LabelFrame(right, text="Rule for selected program", padding=8)
        ed.grid(row=1, column=0, sticky="ew", pady=(8, 0))
        ed.columnconfigure(1, weight=1)
        ttk.Checkbutton(
            ed, text="Keep the launcher alive until the program exits (for launchers/installers)",
            variable=self.var_wait,
        ).grid(row=0, column=0, columnspan=2, sticky="w")
        ttk.Label(ed, text="Only ask when the command line contains:").grid(row=1, column=0, sticky="w", pady=(6, 0))
        ttk.Entry(ed, textvariable=self.var_prompt).grid(row=1, column=1, sticky="ew", padx=(6, 0), pady=(6, 0))
        btns = ttk.Frame(ed)
        btns.grid(row=2, column=0, columnspan=2, sticky="w", pady=(8, 0))
        ttk.Button(btns, text="Update rule", command=self.update_rule).pack(side="left")
        ttk.Button(btns, text="Unlock (remove)", command=self.remove_rule).pack(side="left", padx=6)

        pw = ttk.LabelFrame(right, text="Passwords", padding=8)
        pw.grid(row=2, column=0, sticky="ew", pady=(8, 0))
        ttk.Button(pw, text="Master password\u2026", command=self.master_password).pack(side="left")
        ttk.Button(pw, text="Own password for selected\u2026", command=self.app_password).pack(side="left", padx=6)
        ttk.Button(pw, text="Use master password", command=self.clear_app_password).pack(side="left")

        bottom = ttk.Frame(self)
        bottom.grid(row=1, column=0, columnspan=2, sticky="ew", pady=(10, 0))
        ttk.Button(bottom, text="Apply changes", command=self.apply).pack(side="left")
        ttk.Button(bottom, text="Remove all locks", command=self.remove_all).pack(side="left", padx=6)
        ttk.Label(bottom, textvariable=self.status).pack(side="right")

    # Installed Apps list
    def refresh_installed(self):
        self.status.set("Scanning installed programs\u2026")
        self.update_idletasks()
        try:
            self.installed = discover.discover()
        except Exception:
            self.installed = []
        self.populate_installed()
        self.status.set("Ready.")

    def populate_installed(self):
        self.tv_inst.delete(*self.tv_inst.get_children())
        q = self.search.get().strip().lower()
        for a in self.installed:
            if q and q not in a["name"].lower() and q not in a["exe"]:
                continue
            self.tv_inst.insert("", "end", iid=a["exe"], text=a["name"], values=(a["exe"],))

    def add_selected(self):
        for iid in self.tv_inst.selection():
            self._add_rule(iid)
        self.refresh_locked()

    def browse(self):
        p = filedialog.askopenfilename(title="Choose a program", filetypes=[("Programs", "*.exe")])
        if p:
            self._add_rule(os.path.basename(p).lower())
            self.refresh_locked()

    def _add_rule(self, exe):
        if not any(r["name"] == exe for r in self.locked):
            self.locked.append({"name": exe, "wait": False, "prompt_if": None})

    # Locked list
    def refresh_locked(self):
        self.tv_lock.delete(*self.tv_lock.get_children())
        for r in self.locked:
            self.tv_lock.insert(
                "", "end", iid=r["name"], text=r["name"],
                values=("yes" if r["wait"] else "", r["prompt_if"] or ""),
            )

    def _selected(self):
        sel = self.tv_lock.selection()
        return sel[0] if sel else None

    def _rule(self, name):
        return next((r for r in self.locked if r["name"] == name), None)

    def on_select_locked(self):
        r = self._rule(self._selected())
        if r:
            self.var_wait.set(r["wait"])
            self.var_prompt.set(r["prompt_if"] or "")

    def update_rule(self):
        r = self._rule(self._selected())
        if not r:
            return
        p = self.var_prompt.get().strip()
        if len(p) > 200 or ";" in p or any(ord(c) < 32 for c in p):
            messagebox.showerror("AppLocker", "The text must be under 200 characters and cannot contain ';'.")
            return
        r["wait"] = bool(self.var_wait.get())
        r["prompt_if"] = p or None
        self.refresh_locked()
        self.tv_lock.selection_set(r["name"])

    def remove_rule(self):
        name = self._selected()
        if name:
            self.locked = [r for r in self.locked if r["name"] != name]
            self.refresh_locked()

    # Actions (All need privelage escalation)
    def _report(self, code):
        self.status.set(ec.describe(code))

    def apply(self):
        code = ec.apply(self.locked)
        self._report(code)
        if code in (0, 4):
            self.locked = rules_file.load()
            self.refresh_locked()

    def master_password(self):
        self._report(ec.set_master_password())

    def app_password(self):
        name = self._selected()
        if not name:
            messagebox.showinfo("AppLocker", "Select a locked program first.")
            return
        self._report(ec.set_app_password(name))

    def clear_app_password(self):
        name = self._selected()
        if not name:
            messagebox.showinfo("AppLocker", "Select a locked program first.")
            return
        self._report(ec.clear_app_password(name))

    def remove_all(self):
        if messagebox.askyesno("AppLocker", "Remove ALL locks and per-app passwords?"):
            code = ec.remove_all()
            self._report(code)
            if code == 0:
                self.locked = []
                self.refresh_locked()


def main():
    try:
        import ctypes
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:
        pass
    root = tk.Tk()
    root.title("AppLocker")
    root.minsize(1000, 560)
    App(root)
    root.mainloop()
