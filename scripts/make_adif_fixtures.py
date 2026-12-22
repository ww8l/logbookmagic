#!/usr/bin/env python3
"""Writes the synthetic ADIF test files in fixtures/adif/.

Every call sign, name and QSO here is made up. Bytes are written exactly, so
line endings, byte-order marks and encodings are what each test expects.
Run from the repo root: python3 scripts/make_adif_fixtures.py
"""
from pathlib import Path

OUT = Path("fixtures/adif")


def f(name, value, t=None, count="bytes"):
    """One field. count is "bytes" or "chars" for the length."""
    n = len(value.encode("utf-8")) if count == "bytes" else len(value)
    tc = f":{t}" if t else ""
    return f"<{name}:{n}{tc}>{value}"


def rec(*fields, sep=" ", end="\n"):
    return sep.join(fields) + f"{sep}<EOR>{end}"


def qso(call, date, time, band=None, freq=None, mode="CW", extra=(), count="bytes"):
    fs = [f("STATION_CALLSIGN", "WW8L"), f("CALL", call, count=count), f("QSO_DATE", date), f("TIME_ON", time)]
    if band:
        fs.append(f("BAND", band))
    if freq:
        fs.append(f("FREQ", freq))
    fs.append(f("MODE", mode))
    fs.extend(extra)
    return fs


HEADER = "Made-up test log\n" + f("ADIF_VER", "3.1.5") + "\n" + f("PROGRAMID", "FixtureMaker") + "\n<EOH>\n"


def write(name, data):
    path = OUT / name
    path.write_bytes(data if isinstance(data, bytes) else data.encode("utf-8"))


def main():
    OUT.mkdir(parents=True, exist_ok=True)

    # No header at all: the file starts with a field.
    write("no_header.adi",
          rec(*qso("K9ZZZ", "20260105", "1200", "20m", mode="SSB"))
          + rec(*qso("N0CALL", "20260105", "1210", "40m")))

    # Header fields but no <EOH>.
    write("header_no_eoh.adi",
          "Exported by a program that forgets EOH\n"
          + f("ADIF_VER", "3.1.4") + " " + f("PROGRAMID", "Forgetful") + "\n"
          + rec(*qso("K9ZZZ", "20260105", "1200", "20m"))
          + rec(*qso("N0CALL", "20260105", "1210", "40m")))

    # Header starting with '<' (not allowed by the spec, common in practice).
    write("header_starts_with_tag.adi",
          f("ADIF_VER", "3.1.4") + f("PROGRAMID", "Eager") + "<EOH>\n"
          + rec(*qso("K9ZZZ", "20260105", "1200", "20m")))

    # Tags in mixed case, with and without data-type letters.
    write("tag_case.adi",
          "x\n<adif_ver:5>3.1.5<eoh>\n"
          + "<call:5>K9ZZZ <Qso_Date:8:D>20260105 <time_on:4>1200 <freq:6:N>14.074 <MODE:3>FT8 <eor>\n"
          + "<CALL:6>N0CALL <QSO_DATE:8>20260105 <TIME_ON:6>121530 <BAND:3>40m <mode:2>CW <Eor>\n")

    # Non-ASCII text, lengths counted in bytes.
    nonascii = [("EA4ZZZ", "José Müller", "Ávila"), ("OH9ZZZ", "Jyväskylä Ørsted", "Åland"), ("JA1ZZZ", "山田 太郎", "東京")]
    for count in ("bytes", "chars"):
        body = HEADER
        for i, (call, name, qth) in enumerate(nonascii):
            body += rec(*qso(call, "20260106", f"13{i}0", "20m",
                             extra=[f("NAME", name, count=count), f("QTH", qth, count=count)]))
        write(f"lengths_in_{count}.adi", body)

    # Wrong lengths: too long (swallows the next tag), too short, and too
    # short with a space after the cut.
    write("wrong_length.adi", HEADER
          + "<CALL:5>K9ZZZ <NAME:30>Bob <QSO_DATE:8>20260107 <TIME_ON:4>1400 <BAND:3>20m <MODE:2>CW <EOR>\n"
          + "<CALL:6>N0CALL <NAME:3>Johnson <QSO_DATE:8>20260107 <TIME_ON:4>1405 <BAND:3>20m <MODE:2>CW <EOR>\n"
          + "<CALL:5>W9ZZZ <NAME:4>Mary Ann <QSO_DATE:8>20260107 <TIME_ON:4>1410 <BAND:3>20m <MODE:2>CW <EOR>\n"
          + rec(*qso("K0ZZZ", "20260107", "1415", "20m")))

    # TIME_ON with four and six digits.
    write("time_on_4_and_6.adi", HEADER
          + rec(*qso("K9ZZZ", "20260108", "0930", "20m"))
          + rec(*qso("N0CALL", "20260108", "093045", "20m")))

    # Band without frequency, frequency without band, and both.
    write("band_freq.adi", HEADER
          + rec(*qso("K9ZZZ", "20260109", "1500", band="20M"))
          + rec(*qso("N0CALL", "20260109", "1501", freq="7.0305"))
          + rec(*qso("W9ZZZ", "20260109", "1502", band="10m", freq="28.0749999")))

    # Mode written as a submode.
    write("mode_as_submode.adi", HEADER
          + rec(*qso("K9ZZZ", "20260110", "1600", "20m", freq="14.080", mode="FT4"))
          + rec(*qso("N0CALL", "20260110", "1601", "20m", freq="14.250", mode="USB"))
          + rec(*qso("W9ZZZ", "20260110", "1602", "20m", freq="14.074", mode="FT8"))
          + rec(*qso("K0ZZZ", "20260110", "1603", "20m", freq="14.080", mode="MFSK", extra=[f("SUBMODE", "FT4")])))

    # Application-defined and user-defined fields.
    write("app_and_userdef.adi",
          "Log with extra fields\n"
          + f("ADIF_VER", "3.1.5") + "\n"
          + f("USERDEF1", "SWEATER_SIZE,{S,M,L}", "E") + "\n"
          + f("USERDEF2", "EPC,{1:9999}", "N") + "\n<EOH>\n"
          + rec(*qso("K9ZZZ", "20260111", "1700", "20m",
                     extra=[f("SWEATER_SIZE", "M"), f("EPC", "123"),
                            f("APP_RUMLOG_FLAGS", "x;y"), f("APP_N1MM_POINTS", "1", "N"),
                            f("APP_LOGBOOKMAGIC_ID", "6f1c2a3b-0000-5000-8000-000000000001")])))

    # Line endings: Windows, old Mac (CR only) and mixed; and a BOM.
    def three(sep, end):
        return "".join(rec(*qso(c, "20260112", t, "20m"), sep=sep, end=end)
                       for c, t in [("K9ZZZ", "1800"), ("N0CALL", "1801"), ("W9ZZZ", "1802")])
    write("crlf.adi", ("Made-up\r\n<ADIF_VER:5>3.1.5\r\n<EOH>\r\n" + three("\r\n", "\r\n")))
    write("cr_only.adi", ("Made-up\r<ADIF_VER:5>3.1.5\r<EOH>\r" + three("\r", "\r")))
    write("mixed_endings.adi", ("Made-up\n<ADIF_VER:5>3.1.5\r\n<EOH>\r"
                                + rec(*qso("K9ZZZ", "20260112", "1800", "20m"), sep="\r\n", end="\n")
                                + rec(*qso("N0CALL", "20260112", "1801", "20m"), sep="\n", end="\r")
                                + rec(*qso("W9ZZZ", "20260112", "1802", "20m"), sep=" ", end="\r\n")))
    write("bom.adi", b"\xef\xbb\xbf" + (HEADER + rec(*qso("K9ZZZ", "20260113", "1900", "20m"))).encode())

    # An unfinished last record, as a watched file might be mid-write.
    write("unfinished.adi", HEADER
          + rec(*qso("K9ZZZ", "20260114", "2000", "20m"))
          + rec(*qso("N0CALL", "20260114", "2001", "20m"))
          + f("STATION_CALLSIGN", "WW8L") + " " + f("CALL", "W9ZZZ") + " <QSO_DATE:8>2026")

    # Windows-1252, not UTF-8.
    write("windows1252.adi", (HEADER + rec(*qso("F9ZZZ", "20260115", "2100", "20m",
                                                extra=[f("NAME", "François", count="chars")]))).encode("cp1252"))


if __name__ == "__main__":
    main()
