"""typeport: fonts and text.

A thin layer over the typeport library (Rust, standard library only) through its C interface:
open TrueType and OpenType fonts, find installed fonts by name, measure and shape text, and
find line breaking opportunities by the Unicode Line Breaking Algorithm (UAX #14).
"""

from __future__ import annotations

import ctypes
import math
import numbers
import os
import re
import sys
from pathlib import Path
from typing import NamedTuple

__version__ = "0.1.0"

KERN = 1
LIGATURES = 2

NO_BREAK = 0
BREAK_ALLOWED = 1
BREAK_MANDATORY = 2

_METRIC_FIELDS = (
    "units_per_em", "num_glyphs", "ascender", "descender", "line_gap", "typo_ascender", "typo_descender",
    "typo_line_gap", "win_ascent", "win_descent", "x_height", "cap_height", "weight", "width", "fs_selection",
    "fs_type", "mac_style", "underline_position", "underline_thickness", "strikeout_position", "strikeout_size",
    "subscript_y_size", "subscript_y_offset", "superscript_y_size", "superscript_y_offset", "italic_angle",
    "fixed_pitch", "x_min", "y_min", "x_max", "y_max", "has_os2", "outlines", "symbol", "avg_char_width",
)

_ERRORS = {
    -2: "the file could not be read",
    -3: "the font data ends too soon",
    -4: "not a TrueType or OpenType font",
    -5: "the font lacks a required table",
    -6: "the font file has no such face",
    -7: "a value makes no sense",
    -100: "internal error in the typeport library",
    -101: "a null pointer was passed to the typeport library",
}


_COMPLEX = re.compile("[\u0900-\u109f\u1700-\u17ff\u1900-\u1cff\ua800-\ua82f\ua880-\ua8ff\ua930-\ua9ff\uaa00-\uaadf"
                      "\uabc0-\uabff\U00011000-\U00011fff]")
_UNSPACED = re.compile("[\u0e00-\u0eff\u1000-\u109f\u1780-\u17ff\u1950-\u19df\u1a20-\u1aad\ua9e0-\ua9fe\uaa60-\uaadf]")


class TypeportError(Exception):
    """A font could not be read, or the library could not be loaded."""


class _Metrics(ctypes.Structure):
    _fields_ = [(name, ctypes.c_int32) for name in _METRIC_FIELDS]


class Metrics(NamedTuple):
    """The numbers of a font, in font design units unless the library's documentation says otherwise."""

    units_per_em: int
    num_glyphs: int
    ascender: int
    descender: int
    line_gap: int
    typo_ascender: int
    typo_descender: int
    typo_line_gap: int
    win_ascent: int
    win_descent: int
    x_height: int
    cap_height: int
    weight: int
    width: int
    fs_selection: int
    fs_type: int
    mac_style: int
    underline_position: int
    underline_thickness: int
    strikeout_position: int
    strikeout_size: int
    subscript_y_size: int
    subscript_y_offset: int
    superscript_y_size: int
    superscript_y_offset: int
    italic_angle: int
    fixed_pitch: int
    x_min: int
    y_min: int
    x_max: int
    y_max: int
    has_os2: int
    outlines: int
    symbol: int
    avg_char_width: int


class Found(NamedTuple):
    """An installed font that answers a name."""

    path: str
    index: int
    missing_bold: bool
    missing_italic: bool


def _library_name() -> str:
    if sys.platform == "win32":
        return "typeport.dll"
    return "libtypeport.dylib" if sys.platform == "darwin" else "libtypeport.so"


def _load() -> ctypes.CDLL:
    name = _library_name()
    here = Path(__file__).resolve().parent
    places = [here / name, here.parent.parent / "target" / "release" / name]
    override = os.environ.get("TYPEPORT_LIBRARY")
    if override:
        places.insert(0, Path(override))
    for place in places:
        if place.is_file():
            try:
                return ctypes.CDLL(str(place))
            except OSError as e:
                raise TypeportError(f"the typeport library could not be loaded: {e}") from None
    raise TypeportError("the typeport library was not found; build it with `python tools/build.py`")


_lib = _load()
_p = ctypes.c_void_p
_lib.tp_font_open.restype = _p
_lib.tp_font_open.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_int32)]
_lib.tp_font_from_memory.restype = _p
_lib.tp_font_from_memory.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_int32)]
_lib.tp_font_close.restype = None
_lib.tp_font_close.argtypes = [_p]
_lib.tp_face_count.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
_lib.tp_font_metrics.argtypes = [_p, ctypes.POINTER(_Metrics)]
_lib.tp_font_name.argtypes = [_p, ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t]
_lib.tp_font_glyphs.argtypes = [_p, ctypes.c_char_p, ctypes.c_size_t, _p]
_lib.tp_font_advances.argtypes = [_p, ctypes.c_char_p, ctypes.c_size_t, _p, _p]
_lib.tp_shape.argtypes = [_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, _p, _p, _p, ctypes.c_size_t]
_lib.tp_kern_source.argtypes = [_p]
_lib.tp_has_ligatures.argtypes = [_p]
_lib.tp_shape_script.argtypes = [_p, ctypes.c_char_p, ctypes.c_size_t, _p, _p, ctypes.c_size_t]
_lib.tp_word_breaks.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p]
_lib.tp_line_breaks.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p]
_lib.tp_find_font.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int, ctypes.c_int, ctypes.c_char_p,
                              ctypes.c_size_t, ctypes.POINTER(ctypes.c_uint32), ctypes.POINTER(ctypes.c_uint32)]
_lib.tp_render_glyph.argtypes = [_p, ctypes.c_uint16, ctypes.c_float, ctypes.c_float, ctypes.c_float,
                                 ctypes.POINTER(ctypes.c_int32), ctypes.c_char_p, ctypes.c_size_t]

_lib.tp_bitmap_effect.argtypes = [ctypes.c_uint32, ctypes.c_float, ctypes.POINTER(ctypes.c_int32), ctypes.c_char_p,
                                  ctypes.POINTER(ctypes.c_int32), ctypes.c_char_p, ctypes.c_size_t]

class Glyph(NamedTuple):
    """An 8-bit coverage bitmap: ``data`` is ``height`` rows of ``width`` bytes from the top; its
    top-left corner is ``left`` pixels right of and ``top`` pixels above the glyph origin."""

    width: int
    height: int
    left: int
    top: int
    data: bytes


def _utf32(text: str) -> bytes:
    return text.encode("utf-32-le", "surrogatepass")


def _check(code: int) -> int:
    if code < 0:
        raise TypeportError(_ERRORS.get(code, f"typeport error {code}"))
    return code


class Font:
    """One face of a font file."""

    def __init__(self, path: str | os.PathLike | None = None, index: int = 0, *, data: bytes | None = None):
        err = ctypes.c_int32(0)
        self._handle = None
        self.path = None if path is None else str(path)
        self.index = index
        if data is not None:
            handle = _lib.tp_font_from_memory(data, len(data), index, ctypes.byref(err))
        elif path is not None:
            raw = str(path).encode("utf-8")
            handle = _lib.tp_font_open(raw, len(raw), index, ctypes.byref(err))
        else:
            raise TypeportError("a font needs a path or data")
        if not handle:
            raise TypeportError(_ERRORS.get(err.value, f"typeport error {err.value}"))
        self._handle = handle
        m = _Metrics()
        _check(_lib.tp_font_metrics(handle, ctypes.byref(m)))
        self.metrics = Metrics(*(getattr(m, name) for name in _METRIC_FIELDS))
        self.units_per_em = self.metrics.units_per_em

    def close(self) -> None:
        if self._handle:
            _lib.tp_font_close(self._handle)
            self._handle = None

    def __del__(self):
        if _lib is not None:  # gone when Python is shutting down
            self.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def _name(self, which: int) -> str:
        buf = ctypes.create_string_buffer(512)
        n = _check(_lib.tp_font_name(self._handle, which, buf, len(buf)))
        return buf.raw[:min(n, len(buf))].decode("utf-8", "replace")

    @property
    def family(self) -> str:
        return self._name(1)

    @property
    def subfamily(self) -> str:
        return self._name(2)

    @property
    def full_name(self) -> str:
        return self._name(4)

    @property
    def postscript_name(self) -> str:
        return self._name(6)

    @property
    def kern_source(self) -> str:
        """Where kerning comes from: "", "kern" (the kern table) or "GPOS"."""
        return ("", "kern", "GPOS")[_check(_lib.tp_kern_source(self._handle))]

    @property
    def has_ligatures(self) -> bool:
        return bool(_check(_lib.tp_has_ligatures(self._handle)))

    def glyphs(self, text: str) -> list[int]:
        """The glyph id of each character (0 where the font has none)."""
        n = len(text)
        out = (ctypes.c_uint16 * n)()
        _check(_lib.tp_font_glyphs(self._handle, _utf32(text), n, out))
        return out[:]

    def advances(self, text: str) -> tuple[list[int], list[int]]:
        """(glyph ids, advances in font units) for each character, without kerning or ligatures."""
        n = len(text)
        glyphs = (ctypes.c_uint16 * n)()
        advances = (ctypes.c_int32 * n)()
        _check(_lib.tp_font_advances(self._handle, _utf32(text), n, glyphs, advances))
        return glyphs[:], advances[:]

    def render_glyph(self, glyph: int, px_per_em: float, dx: float = 0.0, dy: float = 0.0) -> Glyph:
        """A glyph's anti-aliased coverage bitmap at ``px_per_em`` pixels per em, shifted right by
        ``dx`` and up by ``dy`` pixels. TrueType (glyf) and CFF outlines.

        A glyph id outside 0 to 65535, a size that is not a positive finite number and a glyph too
        large to draw raise `TypeportError`."""
        if isinstance(glyph, bool) or not isinstance(glyph, numbers.Integral) or not 0 <= glyph <= 65535:
            raise TypeportError(f"glyph id {glyph!r} is outside 0 to 65535")
        for name, value in (("px_per_em", px_per_em), ("dx", dx), ("dy", dy)):
            if isinstance(value, bool) or not isinstance(value, numbers.Real) or not math.isfinite(value):
                raise TypeportError(f"{name} {value!r} is not a finite number")
        if px_per_em <= 0:
            raise TypeportError(f"px_per_em {px_per_em!r} is not positive")
        box = (ctypes.c_int32 * 4)()
        size = _check(_lib.tp_render_glyph(self._handle, glyph, px_per_em, dx, dy, box, None, 0))
        buf = ctypes.create_string_buffer(max(size, 1))
        _check(_lib.tp_render_glyph(self._handle, glyph, px_per_em, dx, dy, box, buf, size))
        return Glyph(box[0], box[1], box[2], box[3], buf.raw[:size])

    def shape(self, text: str, kern: bool = False, ligatures: bool = False) -> tuple[list[int], list[int], list[int]]:
        """(glyph ids, advances in font units, index of each glyph's first character)."""
        n = len(text)
        glyphs = (ctypes.c_uint16 * n)()
        advances = (ctypes.c_int32 * n)()
        clusters = (ctypes.c_uint32 * n)()
        flags = (KERN if kern else 0) | (LIGATURES if ligatures else 0)
        count = _check(_lib.tp_shape(self._handle, _utf32(text), n, flags, glyphs, advances, clusters, n))
        return glyphs[:count], advances[:count], clusters[:count]

    def shape_script(self, text: str) -> list[tuple[int, int, int, int, int, int]] | None:
        """Left-to-right text of a script whose letters change with their neighbours (`is_complex`), shaped by the system's
        own engine (DirectWrite, HarfBuzz): for each glyph (id, advance, how far it moves right and up from its place, index
        of the first character of its syllable, the advance the glyph has by itself), in font units. None where the system has no engine."""
        n = len(text)
        cap = 3 * n + 16
        for _ in range(2):
            glyphs = (ctypes.c_uint16 * cap)()
            places = (ctypes.c_int32 * (5 * cap))()
            count = _check(_lib.tp_shape_script(self._handle, _utf32(text), n, glyphs, places, cap))
            if count <= cap:
                break
            cap = count
        return [(glyphs[i], *places[5 * i:5 * i + 5]) for i in range(count)] or None

    def width(self, text: str, size: float, kern: bool = False, ligatures: bool = False) -> float:
        """The advance width of text in the unit of ``size``."""
        if kern or ligatures:
            advances = self.shape(text, kern, ligatures)[1]
        else:
            advances = self.advances(text)[1]
        return sum(advances) * size / self.units_per_em


def face_count(path: str | os.PathLike) -> int:
    """The number of faces in a font file."""
    raw = str(path).encode("utf-8")
    return _check(_lib.tp_face_count(raw, len(raw)))


def find_font(family: str, bold: bool = False, italic: bool = False) -> Found | None:
    """The installed font that best answers a family name, weight and style, or None."""
    raw = family.encode("utf-8")
    buf = ctypes.create_string_buffer(1024)
    index = ctypes.c_uint32(0)
    flags = ctypes.c_uint32(0)
    n = _lib.tp_find_font(raw, len(raw), int(bold), int(italic), buf, len(buf), ctypes.byref(index), ctypes.byref(flags))
    if n == -1:
        return None
    _check(n)
    return Found(buf.raw[:n].decode("utf-8", "replace"), index.value, bool(flags.value & 1), bool(flags.value & 2))


def system_font_count() -> int:
    """The number of font faces installed on this computer."""
    return _check(_lib.tp_system_font_count())


def is_complex(ch: str) -> bool:
    """Whether a character belongs to a left-to-right script that `Font.shape_script` is for (Devanagari, Thai, Khmer...)."""
    return _COMPLEX.match(ch) is not None


def is_unspaced(ch: str) -> bool:
    """Whether a character belongs to a script written without spaces between its words (Thai, Lao, Khmer, Burmese)."""
    return _UNSPACED.match(ch) is not None


def line_breaks(text: str, words: bool = False) -> bytes:
    """For each character: NO_BREAK, BREAK_ALLOWED or BREAK_MANDATORY after it (UAX #14). With `words` also between the
    words of Thai, Lao, Khmer and Burmese, which are written without spaces (by the system's dictionary, if it has one)."""
    n = len(text)
    out = ctypes.create_string_buffer(n)
    _check(_lib.tp_line_breaks(_utf32(text), n, out))
    if words and _UNSPACED.search(text):
        _check(_lib.tp_word_breaks(_utf32(text), n, out))
    return out.raw


def _effect(kind: int, g: Glyph, amount: float) -> Glyph:
    box_in = (ctypes.c_int32 * 4)(g.width, g.height, g.left, g.top)
    box = (ctypes.c_int32 * 4)()
    size = _check(_lib.tp_bitmap_effect(kind, amount, box_in, g.data, box, None, 0))
    buf = ctypes.create_string_buffer(max(size, 1))
    _check(_lib.tp_bitmap_effect(kind, amount, box_in, g.data, box, buf, size))
    return Glyph(box[0], box[1], box[2], box[3], buf.raw[:size])


def grow(g: Glyph, radius: float) -> Glyph:
    """The bitmap grown by ``radius`` pixels in every direction, rounded and anti-aliased (an edge or border)."""
    return _effect(1, g, radius)


def blur(g: Glyph, sigma: float) -> Glyph:
    """The bitmap blurred with a Gaussian of ``sigma`` pixels, total coverage kept (a soft shadow)."""
    return _effect(2, g, sigma)
