"""讀取 Apple 人機介面指南的一頁並輸出純文字。

用法：
  python read_page.py <頁面名稱> [--all-platforms]
  python read_page.py --list

只輸出到畫面，不存檔。原文的著作權屬於 Apple，不可以放進 repo。
"""

import json
import re
import sys
import urllib.error
import urllib.request

BASE = "https://developer.apple.com/tutorials/data"
INDEX = BASE + "/index/design--human-interface-guidelines"
PAGE = BASE + "/design/human-interface-guidelines/{}.json"
SKIP = {"Resources", "Change log"}
OTHER = ("iOS", "iPadOS", "tvOS", "visionOS", "watchOS")


def fetch(url):
    with urllib.request.urlopen(url, timeout=30) as reply:
        return json.load(reply)


def is_other(title):
    """只屬於其他平台的標題。「macOS, visionOS」這類共用的標題要保留。"""
    return title.startswith(OTHER) and "macOS" not in title


def inline(items, refs):
    out = ""
    for item in items or []:
        kind = item.get("type")
        if kind == "text":
            out += item["text"]
        elif kind == "codeVoice":
            out += "`" + item["code"] + "`"
        elif kind == "strong":
            out += "**" + inline(item["inlineContent"], refs) + "**"
        elif kind == "reference":
            out += refs.get(item["identifier"], {}).get("title", "")
        elif "inlineContent" in item:
            out += inline(item["inlineContent"], refs)
    return out


def blocks(items, refs, every):
    lines = []
    skip = 0  # 正在略過的標題層級，0 表示沒有略過

    def nested(content):
        return " ".join(blocks(content, refs, every))

    for item in items or []:
        kind = item.get("type")
        if kind == "heading":
            level, text = item["level"], item["text"]
            if skip and level > skip:
                continue
            skip = level if text in SKIP or (is_other(text) and not every) else 0
            if not skip:
                lines.append("\n" + "#" * level + " " + text)
        elif skip:
            continue
        elif kind == "paragraph":
            lines.append(inline(item["inlineContent"], refs))
        elif kind in ("unorderedList", "orderedList"):
            lines += ["- " + nested(entry["content"]) for entry in item["items"]]
        elif kind == "table":
            lines += [" | ".join(nested(cell) for cell in row) for row in item["rows"]]
        elif kind == "aside":
            lines.append("NOTE: " + nested(item["content"]))
        elif kind == "tabNavigator":
            for tab in item["tabs"]:
                if every or not is_other(tab["title"]):
                    lines.append("[" + tab["title"] + "]")
                    lines += blocks(tab["content"], refs, every)
        elif kind == "row":
            for column in item["columns"]:
                lines += blocks(column["content"], refs, every)
    return [line for line in lines if line.strip()]


def show_index():
    def walk(node, depth):
        if node.get("path"):
            print("  " * depth + node["path"].rsplit("/", 1)[-1] + "  " + node.get("title", ""))
        for child in node.get("children", []):
            walk(child, depth + 1)

    for nodes in fetch(INDEX)["interfaceLanguages"].values():
        for node in nodes:
            walk(node, 0)


def show_page(name, every):
    page = fetch(PAGE.format(name))
    refs = page.get("references", {})
    print("# " + page["metadata"]["title"])
    print("https://developer.apple.com/design/human-interface-guidelines/" + name)
    print(inline(page.get("abstract"), refs))
    for section in page.get("primaryContentSections", []):
        print("\n".join(blocks(section.get("content"), refs, every)))


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    args = sys.argv[1:]
    if args == ["--list"]:
        show_index()
        return
    every = "--all-platforms" in args
    names = [arg for arg in args if arg != "--all-platforms"]
    if len(names) != 1 or not re.fullmatch(r"[a-z0-9-]+", names[0]) or names[0].startswith("-"):
        sys.exit(__doc__)
    try:
        show_page(names[0], every)
    except urllib.error.HTTPError as error:
        sys.exit(f"讀不到「{names[0]}」（HTTP {error.code}）。用 --list 查頁面名稱。")


if __name__ == "__main__":
    main()
