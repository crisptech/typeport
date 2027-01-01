"""The Python package over the library: values worked from the specifications, and installed fonts
where the computer has them (those tests report themselves as skipped otherwise)."""

from __future__ import annotations

import pytest
import typeport


def test_line_breaks_after_spaces_and_hyphens():
    # UAX #14: LB18 breaks after spaces, LB31 after the hyphen, LB3 at the end.
    assert typeport.line_breaks("ab cd-ef") == bytes([0, 0, 1, 0, 0, 1, 0, 2])


def test_line_breaks_keep_numbers_and_glue():
    assert typeport.line_breaks("($1,234.50)") == bytes([0] * 10 + [2])  # LB25, LB13
    assert typeport.line_breaks("a b\nc") == bytes([0, 0, 0, 2, 2])  # LB12, LB5


def test_line_breaks_between_ideographs_and_beyond_the_bmp():
    assert typeport.line_breaks("一二") == bytes([1, 2])  # LB31 between ID and ID
    assert typeport.line_breaks("a\U0001f600b") == bytes([1, 1, 2])  # one item per character, also past U+FFFF
    assert typeport.line_breaks("") == b""


def test_not_a_font(tmp_path):
    bad = tmp_path / "bad.ttf"
    bad.write_bytes(b"this is not a font file")
    with pytest.raises(typeport.TypeportError):
        typeport.Font(bad)
    with pytest.raises(typeport.TypeportError):
        typeport.Font(tmp_path / "missing.ttf")
    with pytest.raises(typeport.TypeportError):
        typeport.Font(data=b"")


def test_unknown_family_is_not_found():
    assert typeport.find_font("No Such Family 7f3a") is None


@pytest.fixture
def arial():
    found = typeport.find_font("Arial")
    if found is None:
        pytest.skip("Arial is not installed")
    return typeport.Font(found.path, found.index)


def test_installed_font_metrics(arial):
    m = arial.metrics
    assert m.units_per_em == 2048
    assert arial.family == "Arial"
    assert m.outlines == 1
    # The line height Word shows for Arial is (ascender - descender + line gap) / em = 1.1499.
    assert round((m.ascender - m.descender + m.line_gap) / m.units_per_em, 4) == 1.1499


def test_measuring(arial):
    glyphs, advances = arial.advances("Hello")
    assert len(glyphs) == len(advances) == 5 and all(glyphs) and all(a > 0 for a in advances)
    assert arial.width("Hello", 2048) == sum(advances)
    assert arial.glyphs("\U0010ffff") == [0]
    shaped = arial.shape("AV", kern=True)
    plain = arial.shape("AV")
    assert shaped[0] == plain[0] and shaped[2] == [0, 1]
    assert shaped[1][0] < plain[1][0]  # A and V are kerned together in Arial


def test_bold_and_italic_faces():
    found = typeport.find_font("arial", bold=True, italic=True)
    if found is None:
        pytest.skip("Arial is not installed")
    assert not found.missing_bold and not found.missing_italic
    with typeport.Font(found.path, found.index) as f:
        assert f.metrics.weight >= 600
    assert typeport.system_font_count() > 0


def test_render_glyph(arial):
    o = arial.render_glyph(arial.glyphs("O")[0], 48)
    assert o.width > 20 and o.height > 25 and len(o.data) == o.width * o.height
    assert max(o.data) == 255 and min(o.data) == 0
    # the counter of the O is empty, its ring is not
    middle = o.data[(o.height // 2) * o.width:(o.height // 2 + 1) * o.width]
    assert middle[o.width // 2] == 0 and max(middle[:o.width // 4]) == 255
    space = arial.render_glyph(arial.glyphs(" ")[0], 48)
    assert (space.width, space.height, space.data) == (0, 0, b"")


def test_grow_and_blur_keep_place_and_follow_their_shapes():
    square = typeport.Glyph(10, 10, 0, 10, b"\xff" * 100)
    grown = typeport.grow(square, 2.0)
    assert (grown.left, grown.top) == (-3, 13) and len(grown.data) == grown.width * grown.height
    area = sum(grown.data) / 255
    assert abs(area / (100 + 4 * 10 * 2 + 3.14159 * 4) - 1) < 0.02
    soft = typeport.blur(square, 1.5)
    assert abs(sum(soft.data) / 255 / 100 - 1) < 0.01
    assert typeport.grow(typeport.Glyph(0, 0, 0, 0, b""), 2.0).data == b""


def shaper(family):
    found = typeport.find_font(family)
    font = typeport.Font(found.path, found.index) if found else None
    if font is None or font.shape_script("\u0e01" if family.startswith("Leel") else "\u0915") is None:
        pytest.skip(f"no {family}, or no shaping engine")
    return font


def test_hindi_is_reordered_and_joined():
    font = shaper("Nirmala UI")
    ka, shape = font.glyphs("\u0915")[0], font.shape_script
    assert [g[0] for g in shape("\u0915\u093f")][1] == ka  # the sign i is written after ka and drawn before it
    assert [g[4] for g in shape("\u0915\u093f")] == [0, 0]  # one syllable
    assert len(shape("\u0915\u094d\u0937")) == 1  # ka, virama, ssa: one letter, kssa
    two = shape("\u0915 \u0915")
    assert [g[4] for g in two] == [0, 1, 2] and all(g[1] == g[5] for g in two)


def test_a_thai_tone_mark_is_raised_over_a_vowel():
    font = shaper("Leelawadee UI")
    letter, vowel, tone = font.shape_script("\u0e17\u0e35\u0e48")
    assert letter[1] > 0 and vowel[1] == tone[1] == 0 and tone[3] > 0 == vowel[3]


def test_thai_lines_end_between_words_when_the_system_has_a_dictionary():
    text = "\u0e20\u0e32\u0e29\u0e32\u0e44\u0e17\u0e22"  # "language" "Thai"
    plain, words = typeport.line_breaks(text), typeport.line_breaks(text, words=True)
    assert plain == bytes([0] * 6 + [2])
    assert words in (plain, bytes([0, 0, 0, 1, 0, 0, 2]))
    assert typeport.line_breaks("to be, or", words=True) == typeport.line_breaks("to be, or")


def test_which_characters_need_the_engine():
    assert all(map(typeport.is_complex, "\u0915\u0e01\u1780\u1000\u0f40")) and not any(map(typeport.is_complex, "aé\u0627漢 "))
    assert typeport.is_unspaced("\u0e01") and not typeport.is_unspaced("\u0915")


def test_odd_text_is_shaped_without_harm():
    font = shaper("Nirmala UI")
    for text in ("", "\u093f", "\u094d" * 50, "a\u0915\U0001f600", "\u0915" * 5000):
        got = font.shape_script(text) or []
        assert all(0 <= g[4] < len(text) for g in got)


def test_render_glyph_rejects_values_out_of_range(arial):
    g = arial.glyphs("g")[0]
    for glyph, px in [(70000, 48), (-1, 48), (g, float("nan")), (g, float("inf")), (g, -5), (g, 0), (g, 20000)]:
        with pytest.raises(typeport.TypeportError):
            arial.render_glyph(glyph, px)
    assert arial.render_glyph(arial.glyphs(" ")[0], 20000).width == 0  # a space is empty at any size
    np = pytest.importorskip("numpy")  # a number from an array is a number too
    assert arial.render_glyph(np.uint16(g), np.float32(48), np.float32(0.5)) == arial.render_glyph(g, 48, 0.5)
