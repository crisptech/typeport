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
