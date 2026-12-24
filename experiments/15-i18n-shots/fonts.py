"""列出 DirectWrite 的系統字型後備在各語言標記下，替漢字和假名選用的字型。

只讀取系統字型，不寫入任何東西。執行方式是 `python fonts.py`。
"""

import ctypes as C
import sys
import uuid
from ctypes import wintypes as W

TEXT = "直骨角海あ"
BASES = ["Segoe UI Variable Text", "Segoe UI Variable Display"]
LOCALES = ["zh-tw", "zh-cn", "en-us", "ja-jp"]


def method(obj, index, restype, *argtypes):
    vtbl = C.cast(obj, C.POINTER(C.POINTER(C.c_void_p)))[0]
    fn = C.WINFUNCTYPE(restype, C.c_void_p, *argtypes)(vtbl[index])
    return lambda *args: fn(obj, *args)


def check(hr):
    if hr < 0:
        raise OSError(f"HRESULT 0x{hr & 0xFFFFFFFF:08X}")


def analysis_source(text, locale):
    """做出一個只供 MapCharacters 使用的 IDWriteTextAnalysisSource。"""
    text_buf = C.create_unicode_buffer(text)
    locale_buf = C.create_unicode_buffer(locale)
    P = C.c_void_p
    PP = C.POINTER(C.c_void_p)
    PU = C.POINTER(W.UINT)

    def at(_, pos, out, length):
        if pos >= len(text):
            out[0], length[0] = None, 0
        else:
            out[0] = C.addressof(text_buf) + pos * 2
            length[0] = len(text) - pos
        return 0

    def before(_, pos, out, length):
        out[0] = C.addressof(text_buf) if 0 < pos <= len(text) else None
        length[0] = pos if 0 < pos <= len(text) else 0
        return 0

    def locale_name(_, pos, length, out):
        length[0] = max(len(text) - pos, 0)
        out[0] = C.addressof(locale_buf)
        return 0

    def number_substitution(_, pos, length, out):
        length[0] = max(len(text) - pos, 0)
        out[0] = None
        return 0

    callbacks = [
        C.WINFUNCTYPE(C.c_long, P, P, PP)(lambda *_: -2147467262),
        C.WINFUNCTYPE(W.ULONG, P)(lambda _: 1),
        C.WINFUNCTYPE(W.ULONG, P)(lambda _: 1),
        C.WINFUNCTYPE(C.c_long, P, W.UINT, PP, PU)(at),
        C.WINFUNCTYPE(C.c_long, P, W.UINT, PP, PU)(before),
        C.WINFUNCTYPE(C.c_int, P)(lambda _: 0),
        C.WINFUNCTYPE(C.c_long, P, W.UINT, PU, PP)(locale_name),
        C.WINFUNCTYPE(C.c_long, P, W.UINT, PU, PP)(number_substitution),
    ]
    vtbl = (C.c_void_p * 8)(*[C.cast(f, C.c_void_p) for f in callbacks])
    obj = C.pointer(C.cast(vtbl, C.c_void_p))
    return obj, (callbacks, vtbl, text_buf, locale_buf)


def family_name(font):
    family = C.c_void_p()
    check(method(font, 3, C.c_long, C.c_void_p)(C.byref(family)))
    names = C.c_void_p()
    check(method(family, 6, C.c_long, C.c_void_p)(C.byref(names)))
    index, exists = W.UINT(0), W.BOOL(0)
    method(names, 4, C.c_long, W.LPCWSTR, C.c_void_p, C.c_void_p)(
        "en-us", C.byref(index), C.byref(exists)
    )
    buf = C.create_unicode_buffer(256)
    check(method(names, 8, C.c_long, W.UINT, W.LPWSTR, W.UINT)(
        index.value if exists.value else 0, buf, 256
    ))
    return buf.value


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    iid = (C.c_byte * 16).from_buffer_copy(
        uuid.UUID("0439fc60-ca44-4994-8dee-3a9af7b732ec").bytes_le
    )
    factory = C.c_void_p()
    create = C.WinDLL("dwrite").DWriteCreateFactory
    create.restype = C.c_long
    check(create(0, C.byref(iid), C.byref(factory)))
    fallback = C.c_void_p()
    check(method(factory, 26, C.c_long, C.c_void_p)(C.byref(fallback)))
    map_characters = method(
        fallback, 3, C.c_long, C.c_void_p, W.UINT, W.UINT, C.c_void_p, W.LPCWSTR,
        C.c_int, C.c_int, C.c_int, C.c_void_p, C.c_void_p, C.c_void_p,
    )
    for base in BASES:
        for locale in LOCALES:
            source, keep = analysis_source(TEXT, locale)
            pos, runs = 0, []
            while pos < len(TEXT):
                length, font, scale = W.UINT(0), C.c_void_p(), C.c_float(0)
                check(map_characters(
                    source, pos, len(TEXT) - pos, None, base, 400, 0, 5,
                    C.byref(length), C.byref(font), C.byref(scale),
                ))
                name = family_name(font) if font else "（沒有字型）"
                runs.append(f"{TEXT[pos:pos + length.value]} → {name}")
                pos += max(length.value, 1)
            print(base, locale, "，".join(runs), sep="\t")


if __name__ == "__main__":
    main()
