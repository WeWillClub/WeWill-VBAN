use std::borrow::Cow;

use unicode_bidi::{BidiInfo, Level};

/// Active UI text language.
/// Layout ALWAYS stays LTR (buttons, tabs, columns, sliders never flip horizontally);
/// only Persian text strings are contextually reshaped and BiDi-ordered for crisp display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Fa,
}

impl Lang {
    pub fn parse(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("fa")
            || s.trim().eq_ignore_ascii_case("persian")
            || s.trim().eq_ignore_ascii_case("farsi")
        {
            Lang::Fa
        } else {
            Lang::En
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fa => "fa",
        }
    }
}

/// Returns English or visually-shaped Persian text for `egui`'s LTR renderer.
#[inline]
pub fn pick(lang: Lang, en: &'static str, fa: &'static str) -> Cow<'static, str> {
    match lang {
        Lang::En => Cow::Borrowed(en),
        Lang::Fa => Cow::Owned(shape_fa(fa)),
    }
}

/// Shapes a dynamic string containing Persian/Arabic glyphs (no-op for pure Latin).
pub fn shape_if_rtl(text: &str) -> Cow<'_, str> {
    if contains_persian_or_arabic(text) {
        Cow::Owned(shape_fa(text))
    } else {
        Cow::Borrowed(text)
    }
}

/// Contextually reshapes Persian/Arabic glyphs into Presentation Forms-A/B,
/// applies Lam-Alef ligatures, and visually orders mixed BiDi lines for LTR rendering.
pub fn shape_fa(input: &str) -> String {
    if !contains_persian_or_arabic(input) {
        return input.to_string();
    }
    input
        .split('\n')
        .map(shape_fa_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_persian_or_arabic(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        (0x0600..=0x06FF).contains(&u) || (0x0750..=0x077F).contains(&u)
    })
}

/// Contextual forms: `(isolated, final, initial, medial)`.
/// Right-joining letters have `initial == isolated` and `medial == final`.
fn letter_forms(c: char) -> Option<(char, char, char, char, bool)> {
    // Returns (isolated, final, initial, medial, joins_left)
    let entry = match c {
        'ء' => ('\u{FE80}', '\u{FE80}', '\u{FE80}', '\u{FE80}', false),
        'آ' => ('\u{FE81}', '\u{FE82}', '\u{FE81}', '\u{FE82}', false),
        'أ' => ('\u{FE83}', '\u{FE84}', '\u{FE83}', '\u{FE84}', false),
        'ؤ' => ('\u{FE85}', '\u{FE86}', '\u{FE85}', '\u{FE86}', false),
        'إ' => ('\u{FE87}', '\u{FE88}', '\u{FE87}', '\u{FE88}', false),
        'ئ' => ('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}', true),
        'ا' => ('\u{FE8D}', '\u{FE8E}', '\u{FE8D}', '\u{FE8E}', false),
        'ب' => ('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}', true),
        'ة' => ('\u{FE93}', '\u{FE94}', '\u{FE93}', '\u{FE94}', false),
        'ت' => ('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}', true),
        'ث' => ('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}', true),
        'ج' => ('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}', true),
        'ح' => ('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}', true),
        'خ' => ('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}', true),
        'د' => ('\u{FEA9}', '\u{FEAA}', '\u{FEA9}', '\u{FEAA}', false),
        'ذ' => ('\u{FEAB}', '\u{FEAC}', '\u{FEAB}', '\u{FEAC}', false),
        'ر' => ('\u{FEAD}', '\u{FEAE}', '\u{FEAD}', '\u{FEAE}', false),
        'ز' => ('\u{FEAF}', '\u{FEB0}', '\u{FEAF}', '\u{FEB0}', false),
        'س' => ('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}', true),
        'ش' => ('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}', true),
        'ص' => ('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}', true),
        'ض' => ('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}', true),
        'ط' => ('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}', true),
        'ظ' => ('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}', true),
        'ع' => ('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}', true),
        'غ' => ('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}', true),
        'ف' => ('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}', true),
        'ق' => ('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}', true),
        'ك' => ('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}', true),
        'ل' => ('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}', true),
        'م' => ('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}', true),
        'ن' => ('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}', true),
        'ه' => ('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}', true),
        'و' => ('\u{FEED}', '\u{FEEE}', '\u{FEED}', '\u{FEEE}', false),
        'ى' => ('\u{FEEF}', '\u{FEF0}', '\u{FEEF}', '\u{FEF0}', false),
        'ي' => ('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}', true),
        // Persian-specific letters
        'پ' => ('\u{FB56}', '\u{FB57}', '\u{FB58}', '\u{FB59}', true),
        'چ' => ('\u{FB7A}', '\u{FB7B}', '\u{FB7C}', '\u{FB7D}', true),
        'ژ' => ('\u{FB8A}', '\u{FB8B}', '\u{FB8A}', '\u{FB8B}', false),
        'ک' => ('\u{FB8E}', '\u{FB8F}', '\u{FB90}', '\u{FB91}', true),
        'گ' => ('\u{FB92}', '\u{FB93}', '\u{FB94}', '\u{FB95}', true),
        'ی' => ('\u{FBFC}', '\u{FBFD}', '\u{FBFE}', '\u{FBFF}', true),
        // Tatweel
        '\u{0640}' => ('\u{0640}', '\u{0640}', '\u{0640}', '\u{0640}', true),
        _ => return None,
    };
    Some(entry)
}

fn lam_alef_ligature(alef: char) -> Option<(char, char)> {
    match alef {
        'آ' => Some(('\u{FEF5}', '\u{FEF6}')),
        'أ' => Some(('\u{FEF7}', '\u{FEF8}')),
        'إ' => Some(('\u{FEF9}', '\u{FEFA}')),
        'ا' => Some(('\u{FEFB}', '\u{FEFC}')),
        _ => None,
    }
}

#[inline]
fn is_transparent_diacritic(c: char) -> bool {
    let u = c as u32;
    (0x064B..=0x065F).contains(&u) || u == 0x0670
}

fn reshape_chars(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());

    let prev_joins_left = |idx: usize| -> bool {
        let mut i = idx;
        while i > 0 {
            i -= 1;
            let c = chars[i];
            if is_transparent_diacritic(c) {
                continue;
            }
            if c == '\u{200C}' {
                return false; // ZWNJ explicitly breaks joining
            }
            if c == '\u{200D}' {
                return true; // ZWJ forces joining
            }
            return letter_forms(c).map(|f| f.4).unwrap_or(false);
        }
        false
    };

    let next_joins_right = |idx: usize| -> bool {
        let mut i = idx + 1;
        while i < chars.len() {
            let c = chars[i];
            if is_transparent_diacritic(c) {
                i += 1;
                continue;
            }
            if c == '\u{200C}' {
                return false;
            }
            if c == '\u{200D}' {
                return true;
            }
            return letter_forms(c).is_some();
        }
        false
    };

    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\u{200C}' || c == '\u{200D}' {
            // Preserve ZWNJ only implicitly via broken joining; emit hair gap? No, Vazirmatn
            // renders presentation forms cleanly with no missing glyph box when ZWNJ is omitted.
            i += 1;
            continue;
        }

        // Lam-Alef ligature check
        if c == 'ل' && i + 1 < chars.len() {
            if let Some((iso, fin)) = lam_alef_ligature(chars[i + 1]) {
                let join_prev = prev_joins_left(i);
                out.push(if join_prev { fin } else { iso });
                i += 2;
                continue;
            }
        }

        if let Some((iso, fin, ini, med, joins_left)) = letter_forms(c) {
            let jp = prev_joins_left(i);
            let jn = joins_left && next_joins_right(i);
            let shaped = match (jp, jn) {
                (false, false) => iso,
                (true, false) => fin,
                (false, true) => ini,
                (true, true) => med,
            };
            out.push(shaped);
        } else {
            out.push(c);
        }
        i += 1;
    }

    out
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => c,
    }
}

fn shape_fa_line(line: &str) -> String {
    if !contains_persian_or_arabic(line) {
        return line.to_string();
    }
    let shaped = reshape_chars(line);
    // Treat the text string itself as RTL paragraph so mixed "OBS 6980" stays LTR inside Persian.
    // Note: UI container layout remains 100% LTR in egui.
    let bidi_info = BidiInfo::new(&shaped, Some(Level::rtl()));
    if bidi_info.paragraphs.is_empty() {
        return shaped;
    }
    let para = &bidi_info.paragraphs[0];
    let (levels, runs) = bidi_info.visual_runs(para, para.range.clone());
    let mut out = String::with_capacity(shaped.len());
    for run in runs {
        let slice = &shaped[run.clone()];
        let is_rtl = levels[run.start].is_rtl();
        if is_rtl {
            for ch in slice.chars().rev() {
                out.push(mirror_bracket(ch));
            }
        } else {
            out.push_str(slice);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reshapes_persian_letters_and_zwnj() {
        let s = reshape_chars("می‌شود");
        let ch: Vec<char> = s.chars().collect();
        // م (initial) + ی (final, broken by ZWNJ!) + ش (initial) + و (final) + د (isolated)
        assert_eq!(ch.len(), 5);
        assert_eq!(ch[0], '\u{FEE3}'); // م initial
        assert_eq!(ch[1], '\u{FBFD}'); // ی final
        assert_eq!(ch[2], '\u{FEB7}'); // ش initial
        assert_eq!(ch[3], '\u{FEEE}'); // و final
        assert_eq!(ch[4], '\u{FEA9}'); // د isolated
    }

    #[test]
    fn reshapes_persian_specific_and_lam_alef() {
        let g = reshape_chars("گروه");
        assert_eq!(g.chars().next(), Some('\u{FB94}')); // گ initial
        let p = reshape_chars("پخش");
        assert_eq!(p.chars().next(), Some('\u{FB58}')); // پ initial
        let la = reshape_chars("سلام");
        assert!(la.contains('\u{FEFC}')); // lam-alef final ligature
    }

    #[test]
    fn keeps_english_tokens_ltr_inside_persian() {
        let shaped = shape_fa("پورت OBS 6980 است");
        assert!(shaped.contains("OBS 6980"));
    }

    #[test]
    fn leaves_pure_english_untouched() {
        assert_eq!(shape_fa("Master Volume (100%)"), "Master Volume (100%)");
    }
}
