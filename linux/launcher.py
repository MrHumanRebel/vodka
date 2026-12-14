"""VODKA desktop launcher for Linux. All runner setup lives in the Bash wrappers."""
import argparse
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import tempfile
import threading

HERE = Path(__file__).resolve().parent
DEFAULT = "Inherit"
SCALES = {
    "Native": "1.0", "Ultra quality": "0.77", "Quality": "0.6666666666666666",
    "Balanced": "0.58", "Performance": "0.5", "Ultra performance": "0.3333333333333333",
}
OPTIONS = {
    "runner": ("Proton", "Wine"),
    "console": ("Series S", "Series X"),
    "mode": ("Full", "Balanced", "Fast"),
    "resolution": (DEFAULT, "1280x720", "1280x800", "1664x936", "1680x1050", "1920x1080",
                   "1920x1200", "2560x1440", "2560x1600", "3440x1440", "3840x2160", "3840x2400"),
    "frame_rate": (DEFAULT, "20", "30", "40", "60"),
    "display_mode": (DEFAULT, "Borderless", "Windowed"),
    "upscaler": (DEFAULT, "Off", "FSR", "DLSS", "XeSS"),
    "upscaler_scale": (DEFAULT, *SCALES),
    "frame_generation": ("Off", DEFAULT, "2x", "3x", "4x"),
}
PATHS = {
    "game": "Game folder", "proton": "Proton folder", "wine": "Wine executable",
    "proton_prefix": "Proton prefix", "wine_prefix": "Wine prefix",
    "data": "Save folder", "cache": "Cache folder", "fsr": "FSR runtime folder",
}


def config_path():
    base = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    if not base.is_absolute():
        base = Path.home() / ".config"
    return base / "vodka" / "launcher.json"


def settings(path):
    values = {key: choices[0] for key, choices in OPTIONS.items()}
    values.update(dict.fromkeys(PATHS, ""))
    values["game"] = os.environ.get("LARP_GAME_EXE", "")
    if os.environ.get("VODKA_RUNNER") == "wine":
        values["runner"] = "Wine"
    try:
        saved = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return values
    if not isinstance(saved, dict):
        raise ValueError("Expected a settings object")
    for key in values.keys() & saved.keys():
        value = saved[key]
        if not isinstance(value, str) or "\0" in value or (key in OPTIONS and value not in OPTIONS[key]):
            raise ValueError(f"Invalid setting for {key}")
        values[key] = value
    return values


def save(path, values):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = tempfile.NamedTemporaryFile(dir=path.parent, delete=False, mode="w", encoding="utf-8")
    try:
        with tmp:
            json.dump(values, tmp, ensure_ascii=False, indent=2)
        os.replace(tmp.name, path)
    finally:
        Path(tmp.name).unlink(missing_ok=True)


def commands(action, values):
    """Return argv lists and one consistent child environment. Never invoke a shell string."""
    runner = values["runner"].lower()
    env = dict(os.environ, VODKA_RUNNER=runner)
    # A standalone Wine prefix and a Proton compat directory are incompatible.
    # Inherit WINEPREFIX only for the runner selected in the calling shell.
    inherited = os.environ.get("VODKA_RUNNER") or "proton"
    if runner != inherited:
        env.pop("WINEPREFIX", None)
    for key in ("resolution", "frame_rate", "display_mode", "upscaler", "upscaler_scale", "frame_generation"):
        choice = values[key]
        if choice != DEFAULT:
            env["LARP_" + key.upper()] = SCALES[choice] if key == "upscaler_scale" else choice.lower()
    paths = {"data": "LARP_LINUX_DATA", "cache": "LARP_LINUX_CACHE", "fsr": "LARP_FSR_PATH",
             runner + "_prefix": "WINEPREFIX", runner: "WINE" if runner == "wine" else "PROTONPATH"}
    for key, variable in paths.items():
        if values[key]:
            env[variable] = os.path.expanduser(values[key])
    setup = ["bash", str(HERE / "setup.sh")]
    run = ["bash", str(HERE / "run.sh")]
    if action == "compiler":
        return [[*setup, "--install-compiler"]], env
    base = Path(env.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "vodka"

    def prefix(name):
        original = os.environ.get("WINEPREFIX") if name == inherited else None
        return Path(values[name + "_prefix"] or original or base / name).expanduser().resolve()

    if prefix("wine") == prefix("proton"):
        raise ValueError("Choose separate Wine and Proton prefixes.")
    game = os.path.expanduser(values["game"])
    if not os.path.isabs(game) or any(c in game for c in "\r\n\0"):
        raise ValueError("Select an absolute game folder or executable path.")
    for key in paths:
        if values[key] and not os.path.isabs(env[paths[key]]):
            raise ValueError(f"Use an absolute path for {PATHS[key]}.")
    options = [game, "--", "--console", values["console"].lower().replace(" ", "-")]
    if action == "check":
        return [[*setup, "--check"], [*run, "--print-env", *options]], env
    if action == "prepare":
        return [[*run, "--prepare", values["mode"].lower(), game]], env
    if action == "play":
        return [[*run, *options]], env
    raise ValueError("Unknown action")


class Preparation:
    def __init__(self):
        self.progress = 0
        self.warning = ""
        self.cache_error = ""
        self.unsupported_mesh = 0
        self.prepared = 0
        self.skipped = 0
        self.summary = ""

    def read(self, line):
        if match := re.search(r"PROGRESS (\d+)/(\d+)", line):
            self.progress = min(100, 100 * int(match[1]) / max(1, int(match[2])))
        # stderr warnings can arrive on either side of the stdout summary.
        if match := re.fullmatch(r"Shader preparation: ([1-9][0-9]{0,19}) (.+)", line):
            count, message = int(match[1]), match[2]
            if count > 2**64 - 1:
                return
            if message == "mesh pipeline checks unsupported on this device.":
                self.unsupported_mesh = count
            elif message == "shader cache errors.":
                errors = "error" if count == 1 else "errors"
                self.cache_error = f"{count} shader cache {errors}. Check free space and write access."
            elif message.startswith("pipeline checks failed."):
                self.warning = f"{count} pipeline checks failed. See log."
            return
        if match := re.search(r"prepared\s+(\d+)/(\d+) shaders", line):
            done, total = map(int, match.groups())
            self.summary = line.strip()
            self.prepared = done
            self.skipped = total - done
            if total == 0:
                self.warning = "No shaders found. Check the game folder."
            elif done > total and not self.warning:
                self.warning = "Invalid preparation summary. Check the log."

    def result(self, mode):
        if self.cache_error:
            return self.cache_error
        if self.warning:
            return self.warning
        if not self.summary:
            return "No preparation summary received. Check the log."
        if self.skipped:
            if not self.prepared:
                return "No shaders translated. Check the log."
            noun = "shader" if self.skipped == 1 else "shaders"
            skipped = f"{self.skipped} {noun} skipped."
            if mode == "Fast":
                return f"Translation finished. {skipped} Pipelines will compile during play."
            return f"{skipped} See log."
        if mode == "Fast":
            return "Translation complete. Pipelines will compile during play."
        pipelines = re.search(r"\b([1-9]\d*) pipelines\b", self.summary)
        if self.unsupported_mesh:
            count = pipelines[1] if pipelines else "No"
            validated = "1 pipeline validated." if count == "1" else f"{count} pipelines validated."
            checks = "check" if self.unsupported_mesh == 1 else "checks"
            return (f"Translation complete. {validated} "
                    f"{self.unsupported_mesh} mesh pipeline {checks} unsupported on this device.")
        if not pipelines:
            return "No pipelines confirmed. Check the log."
        return f"{mode} preparation complete."


def execute(steps, env, events):
    """Drain both output streams off the Tk thread, including on a long first launch."""
    try:
        for argv in steps:
            with subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  text=True, encoding="utf-8", errors="replace") as process:
                for line in process.stdout:
                    events.put(("line", line.rstrip()[:4096]))
                code = process.wait()
                if code:
                    events.put(("exit", code))
                    return
        events.put(("exit", 0))
    except OSError as error:
        events.put(("line", str(error)))
        events.put(("exit", 1))


class Launcher:
    def __init__(self, root, path):
        from tkinter import StringVar, Text, ttk
        self.root, self.path = root, path
        self.busy = False
        self.events = queue.Queue(maxsize=2048)
        self.fields = []
        self.values = {key: StringVar(root, val) for key, val in settings(path).items()}
        root.title("VODKA  /  Linux")
        root.protocol("WM_DELETE_WINDOW", self.close)
        bg, panel, border, text, muted, orange = "#141619", "#21252b", "#343941", "#f6f6f7", "#bec3cd", "#ff883e"
        style = ttk.Style(root)
        style.theme_use("clam")
        style.configure(".", background=bg, foreground=text, bordercolor=bg, lightcolor=bg,
                        darkcolor=bg, fieldbackground=panel, selectbackground=border)
        style.configure("TNotebook.Tab", padding=(16, 9), background=bg, foreground=muted,
                        bordercolor=bg, lightcolor=bg, darkcolor=bg)
        style.map("TNotebook.Tab", foreground=[("selected", orange)], background=[("selected", panel)])
        style.configure("TButton", background=border, padding=(12, 8), borderwidth=0)
        style.map("TButton", background=[("active", "#48505c")], foreground=[("disabled", "#91969e")])
        style.configure("Play.TButton", background=orange, foreground=bg, font="TkHeadingFont", width=14)
        style.map("Play.TButton", background=[("disabled", border), ("active", "#ffaa6e")])
        style.configure("TCombobox", arrowcolor=text, padding=5)
        style.map("TCombobox", fieldbackground=[("readonly", panel)], foreground=[("readonly", text)])
        style.configure("TEntry", padding=6, insertcolor=text)
        style.configure("Horizontal.TProgressbar", background=orange, troughcolor=border, thickness=5)
        root.option_add("*TCombobox*Listbox.background", panel)
        root.option_add("*TCombobox*Listbox.foreground", text)
        page = ttk.Frame(root, padding=(22, 16))
        page.pack(fill="both", expand=True)
        heading = ttk.Frame(page)
        heading.pack(fill="x", pady=(0, 14))
        ttk.Label(heading, text="VODKA", font=("Sans", 18, "bold")).pack(side="left")
        ttk.Label(heading, text="LINUX", foreground=orange).pack(side="left", padx=12)
        self.tabs = ttk.Notebook(page)
        self.tabs.pack(fill="both", expand=True)
        game, paths, self.logtab = (ttk.Frame(self.tabs, padding=(4, 12)) for _ in range(3))
        for tab, title in [(game, "Game"), (paths, "Setup"), (self.logtab, "Log")]:
            self.tabs.add(tab, text=title)

        def browse(key):
            from tkinter import filedialog
            dialog = filedialog.askopenfilename if key == "wine" else filedialog.askdirectory
            selected = dialog(title=PATHS[key], parent=root)
            if selected:
                self.values[key].set(selected)

        def entry(tab, row, key):
            ttk.Label(tab, text=PATHS[key]).grid(row=row, column=0, sticky="w", padx=(0, 10))
            field = ttk.Entry(tab, textvariable=self.values[key], width=32)
            field.grid(row=row, column=1, columnspan=2, sticky="ew", pady=3)
            button = ttk.Button(tab, text="Browse…", command=lambda: browse(key))
            button.grid(row=row, column=3, sticky="e", padx=(8, 0))
            self.fields.extend((field, button))

        def choice(tab, row, col, label, key):
            ttk.Label(tab, text=label).grid(row=row, column=col, sticky="w", padx=(14 if col else 0, 10))
            field = ttk.Combobox(tab, textvariable=self.values[key], values=OPTIONS[key],
                                 width=15, state="readonly")
            field.grid(row=row, column=col + 1, sticky="ew", pady=5)
            self.fields.append(field)

        for col in (1, 3):
            game.columnconfigure(col, weight=1)
        paths.columnconfigure(1, weight=1)
        entry(game, 0, "game")
        for i, (name, label) in enumerate([
                ("runner", "Runner"), ("console", "Console"), ("resolution", "Resolution"),
                ("frame_rate", "FPS limit"), ("display_mode", "Display"), ("upscaler", "Upscaler"),
                ("upscaler_scale", "Render scale"), ("frame_generation", "Frame generation")]):
            choice(game, i // 2 + 1, (i % 2) * 2, label, name)
        ttk.Separator(game).grid(row=5, columnspan=4, sticky="ew", pady=10)
        choice(game, 6, 0, "Shaders", "mode")
        self.hint = StringVar(root)

        def hint(*_):
            self.hint.set({"Full": "Prepare all available pipelines.",
                           "Balanced": "Compute and previously used graphics.",
                           "Fast": "Translate only. Compile during play."}[self.values["mode"].get()])
        self.values["mode"].trace_add("write", hint)
        hint()
        ttk.Label(game, textvariable=self.hint, foreground=muted).grid(row=6, column=2, columnspan=2, sticky="w", padx=14)
        ttk.Label(game, text="Inherit keeps environment and F10 settings. Upscalers may require extra runtimes.",
                  foreground=muted).grid(row=7, columnspan=4, sticky="w", pady=(12, 6))
        ttk.Label(game, text="First launch? Install the shader compiler in Setup, then prepare shaders.",
                  foreground=muted).grid(row=8, columnspan=4, sticky="w")
        for row, key in enumerate(list(PATHS)[1:]):
            entry(paths, row, key)
        ttk.Label(paths, text="Blank paths use your environment or automatic defaults. Set only the runner you use.",
                  foreground=muted).grid(row=7, columnspan=4, sticky="w", pady=8)
        self.install = ttk.Button(paths, text="Install shader compiler…", command=lambda: self.start("compiler"))
        self.install.grid(row=8, columnspan=4, sticky="w")
        self.fields.append(self.install)
        log_actions = ttk.Frame(self.logtab)
        log_actions.pack(side="bottom", fill="x", pady=(8, 0))
        ttk.Label(log_actions, text="Last 1,500 lines. Review paths before sharing.", foreground=muted).pack(side="left")
        ttk.Button(log_actions, text="Save log…", command=self.save_log).pack(side="right")
        self.log = Text(self.logtab, width=65, height=12, wrap="word", bg=panel, fg=text,
                        relief="flat", padx=8, pady=8, state="disabled")
        scroll = ttk.Scrollbar(self.logtab, command=self.log.yview)
        self.log.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        self.log.pack(fill="both", expand=True)
        self.status = StringVar(root, "Choose your game folder, then check setup.")
        ttk.Label(page, textvariable=self.status, wraplength=660).pack(anchor="w", pady=(10, 6))
        self.bar = ttk.Progressbar(page, length=620)
        self.bar.pack(fill="x", pady=(0, 14))
        actions = ttk.Frame(page)
        actions.pack(fill="x")
        for label, action, side in [("Check setup", "check", "left"), ("Play", "play", "right"),
                                    ("Prepare shaders", "prepare", "right")]:
            button = ttk.Button(actions, text=label, command=lambda name=action: self.start(name),
                                style="Play.TButton" if action == "play" else "TButton")
            button.pack(side=side, padx=(0, 8 if action == "prepare" else 0))
            self.fields.append(button)
        root.update_idletasks()
        root.minsize(root.winfo_reqwidth(), root.winfo_reqheight())

    def save_log(self):
        from tkinter import filedialog, messagebox
        filename = filedialog.asksaveasfilename(parent=self.root, title="Save recent output",
                                                initialfile="vodka.log", defaultextension=".log")
        if filename:
            try:
                Path(filename).write_text(self.log.get("1.0", "end-1c"), encoding="utf-8")
            except OSError as exc:
                messagebox.showerror("Cannot save log", str(exc))

    def persist(self):
        values = {key: var.get() for key, var in self.values.items()}
        save(self.path, values)
        return values

    def close(self):
        if self.busy:
            self.status.set("Close the game or wait for the current task to finish first.")
            return
        try:
            self.persist()
        except OSError as exc:
            from tkinter import messagebox
            if not messagebox.askyesno("Settings could not be saved", f"{exc}\nClose without saving?"):
                return
        self.root.destroy()

    def start(self, action):
        from tkinter import messagebox
        if self.busy:
            return
        if action == "compiler" and not messagebox.askokcancel(
                "Microsoft shader compiler", "Review the Microsoft Windows SDK license before continuing.\n\n"
                "Download the compiler from Microsoft, verify both checksums and install it beside vodka.exe?"):
            return
        try:
            values = self.persist()
            steps, env = commands(action, values)
        except (OSError, ValueError, RuntimeError) as exc:
            self.status.set(str(exc))
            return
        self.busy = True
        self.prep = Preparation()
        self.action = action
        for field in self.fields:
            field.state(["disabled"])
        self.status.set({"compiler": "Installing compiler…", "check": "Checking files and runner…",
                         "prepare": "Preparing shaders…", "play": "Game running"}[action])
        self.bar.configure(mode="indeterminate")
        self.bar.start()
        self.append([f"— {self.status.get()} —"])
        threading.Thread(target=execute, args=(steps, env, self.events), daemon=True).start()
        self.root.after(60, self.poll)

    def append(self, lines):
        follow = self.log.yview()[1] >= 0.99
        self.log.configure(state="normal")
        self.log.insert("end", "\n".join(lines) + "\n")
        self.log.delete("1.0", "end - 1500 lines")
        if follow:
            self.log.see("end")
        self.log.configure(state="disabled")

    def poll(self):
        lines = []
        for _ in range(512):
            try:
                kind, value = self.events.get_nowait()
            except queue.Empty:
                break
            if kind == "exit":
                self.busy = False
                self.bar.stop()
                self.bar.configure(mode="determinate", value=0)
                for field in self.fields:
                    field.state(["!disabled"])
                if value:
                    detail = self.prep.cache_error or "See log for details."
                    self.status.set(f"Task failed (exit {value}). {detail}")
                    self.tabs.select(self.logtab)
                elif self.action == "prepare":
                    self.status.set(self.prep.result(self.values["mode"].get()))
                    self.bar["value"] = self.prep.progress
                else:
                    self.status.set({"compiler": "Compiler installed. Run Check setup.",
                                     "check": "Files and runner found. GPU compatibility still needs testing.",
                                     "play": "Game closed."}[self.action])
                lines.append(self.status.get())
                break
            lines.append(value)
            if self.action == "prepare":
                self.prep.read(value)
        if lines:
            self.append(lines)
        if self.busy:
            if self.prep.progress:
                self.bar.stop()
                self.bar.configure(mode="determinate", value=self.prep.progress)
                self.status.set(f"Preparing shaders… {self.prep.progress:.0f}%")
            self.root.after(60, self.poll)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    if sys.version_info < (3, 10):
        sys.exit("Install Python 3.10 or newer to use the desktop launcher.")
    try:
        import tkinter as tk
    except ImportError:
        sys.exit("Install Python Tk (python3-tk on Ubuntu) or use bash linux/run.sh --help.")
    try:
        root = tk.Tk()
    except tk.TclError as error:
        sys.exit(f"Cannot open a desktop window ({error}). Try bash linux/run.sh --help.")
    path = config_path()
    try:
        Launcher(root, path)
    except (OSError, ValueError) as error:
        from tkinter import messagebox
        messagebox.showerror("Unable to read launcher settings", f"{path}\n{error}\nCorrect or rename the file to continue.")
        return 1
    root.mainloop()
    return 0


if __name__ == "__main__":
    sys.exit(main())
