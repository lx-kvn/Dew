"""實驗 16：在各種終端機輸入 dew，記錄執行的是命令列或畫面。

從 repo 根目錄執行：python -X utf8 experiments/16-dew-com/run.py
每次都帶 `--settings`。命令列不認得這個參數，會印出用法並回傳 2。打包工具收到這個參數時不讀寫使用者的設定。
只修改子行程的 PATH，不修改系統的設定。
"""
import os, shutil, subprocess, sys, time
from pathlib import Path

REL = Path("../編譯產物/cargo-target/release")
BASE = Path("../實驗/16-輸出/dew-com").resolve()
BOTH = BASE / "both"
BOTH.mkdir(parents=True, exist_ok=True)
shutil.copy2(REL / "Dew.exe", BOTH / "Dew.exe")
shutil.copy2(REL / "dew-builder.exe", BOTH / "Dew.com")
# 做法 B：畫面在上一層，命令列單獨放在 bin 資料夾，只有 bin 加進 PATH。
BIN = BASE / "split" / "bin"
BIN.mkdir(parents=True, exist_ok=True)
shutil.copy2(REL / "Dew.exe", BIN.parent / "Dew.exe")
shutil.copy2(REL / "dew-builder.exe", BIN / "dew.exe")
# 這個變數會讓命令提示字元不搜尋目前的資料夾。一般的電腦沒有設定，執行這支程式的環境可能有。
os.environ.pop("NoDefaultCurrentDirectoryInExePath", None)

CMD = os.path.expandvars(r"%SystemRoot%\System32\cmd.exe")
PS5 = os.path.expandvars(r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe")
PS7 = shutil.which("pwsh")
BASH = os.path.expandvars(r"%ProgramFiles%\Git\bin\bash.exe")
A = "--settings"


def gui():
    """從測試資料夾啟動的 Dew.exe 的 PID。"""
    q = "Get-CimInstance Win32_Process -Filter \"Name='Dew.exe'\" | % { \"$($_.ProcessId)|$($_.ExecutablePath)\" }"
    r = subprocess.run([PS5, "-NoProfile", "-Command", q], capture_output=True, text=True, errors="replace")
    rows = [l.split("|", 1) for l in r.stdout.splitlines() if "|" in l]
    return [int(p) for p, e in rows if "dew-com" in e.lower()]


def case(name, args, path=(BOTH,), cwd=None, env=None):
    e = dict(os.environ, **(env or {}))
    e["PATH"] = os.pathsep.join([*map(str, path), e["PATH"]])
    old, os.environ["PATH"] = os.environ["PATH"], e["PATH"]  # CreateProcess 以呼叫端的 PATH 尋找程式
    log = BASE / "out.txt"
    t = time.time()
    with open(log, "wb") as f:
        try:
            p = subprocess.Popen(args, env=e, cwd=cwd or os.environ["SystemRoot"], stdout=f, stderr=f, stdin=subprocess.DEVNULL)
            try:
                code = p.wait(2)
            except subprocess.TimeoutExpired:
                code = "未結束"
        except OSError as x:
            p, code = None, type(x).__name__
    os.environ["PATH"] = old
    dt = time.time() - t
    out = log.read_bytes().decode("utf-8", "replace")
    time.sleep(0.5)
    pids = gui()
    for pid in pids:
        subprocess.run(["taskkill", "/f", "/pid", str(pid)], capture_output=True)
    if p and p.poll() is None:
        p.wait(5)
    who = "+".join(x for x, y in (("命令列", "dew-builder" in out), ("畫面", bool(pids))) if y) or "都沒有執行"
    extra = [l.strip() for l in out.splitlines() if l.startswith("@")]
    print(f"| {name} | {who} | {code} | {dt:.2f} | {' '.join(extra)} |", flush=True)


def table(title, path):
    print(f"\n{title}\n\n| 情況 | 執行的程式 | 結束代碼 | 秒 | 備註 |\n|---|---|---|---|---|")
    here = path[0]
    ps = f"dew {A}; $c=$LASTEXITCODE; \"@ LASTEXITCODE=$c\"; exit $c"
    case("命令提示字元：dew", [CMD, "/d", "/c", f"dew {A}"], path)
    case("命令提示字元：dew.exe", [CMD, "/d", "/c", f"dew.exe {A}"], path)
    case("命令提示字元：在程式的資料夾輸入 dew", [CMD, "/d", "/c", f"dew {A}"], (), here)
    for n, exe in (("Windows PowerShell 5.1", PS5), ("PowerShell 7", PS7)):
        if exe:
            case(f"{n}：dew", [exe, "-NoProfile", "-Command", ps], path)
            case(f"{n}：dew.exe", [exe, "-NoProfile", "-Command", f"dew.exe {A}"], path)
            case(f"{n}：在程式的資料夾輸入 .\\dew", [exe, "-NoProfile", "-Command", ps.replace("dew", ".\\dew", 1)], (), here)
            case(f"{n}：Start-Process dew", [exe, "-NoProfile", "-Command", f"Start-Process dew -ArgumentList {A} -NoNewWindow -Wait"], path)
    if os.path.exists(BASH):
        case("Git Bash：dew", [BASH, "-c", f"dew {A}"], path)
    case("其他程式以 CreateProcess 執行 dew", f"dew {A}", path)
    case("PATHEXT 沒有 .COM：命令提示字元", [CMD, "/d", "/c", f"dew {A}"], path, env={"PATHEXT": ".EXE;.BAT;.CMD"})


table("## 做法 A：Dew.com 和 Dew.exe 放在同一個資料夾", (BOTH,))
table("## 做法 B：命令列是 bin\\dew.exe，畫面是上一層的 Dew.exe", (BIN,))
print("\n剩下的測試行程：", gui())
