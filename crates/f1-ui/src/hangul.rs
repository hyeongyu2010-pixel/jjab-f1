//! 2-beolsik Hangul composition from physical keys, and a one line editor.
//! The engine only reports key positions, so the IME is done here.

const CHO: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const JUNG: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
/// Index 0 is "no final".
const JONG: &str = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
const VOWELS: [(char, char, char); 7] = [
    ('ㅗ', 'ㅏ', 'ㅘ'),
    ('ㅗ', 'ㅐ', 'ㅙ'),
    ('ㅗ', 'ㅣ', 'ㅚ'),
    ('ㅜ', 'ㅓ', 'ㅝ'),
    ('ㅜ', 'ㅔ', 'ㅞ'),
    ('ㅜ', 'ㅣ', 'ㅟ'),
    ('ㅡ', 'ㅣ', 'ㅢ'),
];
const FINALS: [(char, char, char); 11] = [
    ('ㄱ', 'ㅅ', 'ㄳ'),
    ('ㄴ', 'ㅈ', 'ㄵ'),
    ('ㄴ', 'ㅎ', 'ㄶ'),
    ('ㄹ', 'ㄱ', 'ㄺ'),
    ('ㄹ', 'ㅁ', 'ㄻ'),
    ('ㄹ', 'ㅂ', 'ㄼ'),
    ('ㄹ', 'ㅅ', 'ㄽ'),
    ('ㄹ', 'ㅌ', 'ㄾ'),
    ('ㄹ', 'ㅍ', 'ㄿ'),
    ('ㄹ', 'ㅎ', 'ㅀ'),
    ('ㅂ', 'ㅅ', 'ㅄ'),
];

/// The jamo on a letter key of the standard Korean layout.
pub fn jamo(letter: char, shift: bool) -> Option<char> {
    const PLAIN: &str = "ㅁㅠㅊㅇㄷㄹㅎㅗㅑㅓㅏㅣㅡㅜㅐㅔㅂㄱㄴㅅㅕㅍㅈㅌㅛㅋ";
    let i = (letter.to_ascii_uppercase() as u32).checked_sub('A' as u32)?;
    let plain = PLAIN.chars().nth(i as usize)?;
    if !shift {
        return Some(plain);
    }
    Some(match plain {
        'ㅂ' => 'ㅃ',
        'ㅈ' => 'ㅉ',
        'ㄷ' => 'ㄸ',
        'ㄱ' => 'ㄲ',
        'ㅅ' => 'ㅆ',
        'ㅐ' => 'ㅒ',
        'ㅔ' => 'ㅖ',
        c => c,
    })
}

fn index(set: &str, c: char) -> Option<u32> {
    set.chars().position(|x| x == c).map(|i| i as u32)
}

fn join(table: &[(char, char, char)], a: char, b: char) -> Option<char> {
    table.iter().find(|t| t.0 == a && t.1 == b).map(|t| t.2)
}

fn split(table: &[(char, char, char)], c: char) -> Option<(char, char)> {
    table.iter().find(|t| t.2 == c).map(|t| (t.0, t.1))
}

/// The syllable being composed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Composer {
    cho: Option<char>,
    jung: Option<char>,
    jong: Option<char>,
}

impl Composer {
    pub fn is_empty(&self) -> bool {
        *self == Composer::default()
    }

    pub fn text(&self) -> Option<char> {
        match (self.cho, self.jung) {
            (Some(c), Some(v)) => {
                let n = index(CHO, c)? * 588
                    + index(JUNG, v)? * 28
                    + self.jong.and_then(|j| index(JONG, j)).unwrap_or(0);
                char::from_u32(0xac00 + n)
            }
            (c, v) => c.or(v),
        }
    }

    /// Add a jamo; returns a syllable that is now finished.
    pub fn push(&mut self, j: char) -> Option<char> {
        if JUNG.contains(j) {
            if let Some(f) = self.jong {
                // The final moves to the next syllable.
                let (keep, next) = match split(&FINALS, f) {
                    Some((a, b)) => (Some(a), b),
                    None => (None, f),
                };
                self.jong = keep;
                let done = self.text();
                *self = Composer {
                    cho: Some(next),
                    jung: Some(j),
                    jong: None,
                };
                return done;
            }
            if let Some(v) = self.jung {
                if let Some(both) = join(&VOWELS, v, j) {
                    self.jung = Some(both);
                    return None;
                }
                return self.restart(None, Some(j));
            }
            self.jung = Some(j);
            return None;
        }
        match (self.cho, self.jung, self.jong) {
            (Some(_), Some(_), None) if index(JONG, j).is_some() => self.jong = Some(j),
            (Some(_), Some(_), Some(f)) => match join(&FINALS, f, j) {
                Some(both) => self.jong = Some(both),
                None => return self.restart(Some(j), None),
            },
            _ => return self.restart(Some(j), None),
        }
        None
    }

    fn restart(&mut self, cho: Option<char>, jung: Option<char>) -> Option<char> {
        let done = self.text();
        *self = Composer {
            cho,
            jung,
            jong: None,
        };
        done
    }

    /// Remove the last jamo; false if there was nothing to remove.
    pub fn backspace(&mut self) -> bool {
        if let Some(f) = self.jong {
            self.jong = split(&FINALS, f).map(|p| p.0);
        } else if let Some(v) = self.jung {
            self.jung = split(&VOWELS, v).map(|p| p.0);
        } else if self.cho.is_some() {
            self.cho = None;
        } else {
            return false;
        }
        true
    }
}

/// An edit key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Char(char),
    /// A letter key, composed into Hangul when Korean is on.
    Letter(char, bool),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Toggle,
    Clear,
}

/// The edit a physical key makes.
pub fn key_edit(code: &str, shift: bool) -> Option<Edit> {
    if let Some(l) = code.strip_prefix("Key") {
        return l.chars().next().map(|c| Edit::Letter(c, shift));
    }
    let pick = |a: char, b: char| Some(Edit::Char(if shift { b } else { a }));
    if let Some(d) = code.strip_prefix("Digit") {
        let n = d.chars().next()?.to_digit(10)? as usize;
        let s = ")!@#$%^&*(".chars().nth(n)?;
        return pick(d.chars().next()?, s);
    }
    if let Some(d) = code.strip_prefix("Numpad") {
        if d.len() == 1 {
            return d.chars().next().map(Edit::Char);
        }
    }
    match code {
        "Space" if shift => Some(Edit::Toggle),
        "Space" => Some(Edit::Char(' ')),
        "Minus" => pick('-', '_'),
        "Equal" => pick('=', '+'),
        "BracketLeft" => pick('[', '{'),
        "BracketRight" => pick(']', '}'),
        "Backslash" => pick('\\', '|'),
        "Semicolon" => pick(';', ':'),
        "Quote" => pick('\'', '"'),
        "Backquote" => pick('`', '~'),
        "Comma" => pick(',', '<'),
        "Period" => pick('.', '>'),
        "Slash" => pick('/', '?'),
        "NumpadDecimal" => Some(Edit::Char('.')),
        "Backspace" => Some(Edit::Backspace),
        "Delete" => Some(Edit::Delete),
        "ArrowLeft" => Some(Edit::Left),
        "ArrowRight" => Some(Edit::Right),
        "Home" => Some(Edit::Home),
        "End" => Some(Edit::End),
        "AltRight" | "Lang1" | "CapsLock" => Some(Edit::Toggle),
        _ => None,
    }
}

/// A one line text field being edited.
#[derive(Clone, Debug, Default)]
pub struct Editor {
    before: String,
    after: String,
    composer: Composer,
    /// Korean input is on.
    pub korean: bool,
    /// Longest length in characters.
    pub max: usize,
}

impl Editor {
    pub fn new(text: &str, max: usize, korean: bool) -> Editor {
        Editor {
            before: text.chars().take(max).collect(),
            max,
            korean,
            ..Default::default()
        }
    }

    pub fn text(&self) -> String {
        let mut s = self.before.clone();
        s.extend(self.composer.text());
        s.push_str(&self.after);
        s
    }

    /// Text left of the caret, and the syllable being composed.
    pub fn caret(&self) -> (&str, Option<char>) {
        (&self.before, self.composer.text())
    }

    fn len(&self) -> usize {
        self.before.chars().count()
            + self.after.chars().count()
            + usize::from(!self.composer.is_empty())
    }

    fn commit(&mut self) {
        self.before.extend(self.composer.text());
        self.composer = Composer::default();
    }

    fn insert(&mut self, c: char) {
        if self.len() < self.max {
            self.before.push(c);
        }
    }

    pub fn edit(&mut self, e: Edit) {
        match e {
            Edit::Letter(l, shift) => {
                if self.korean {
                    if let Some(j) = jamo(l, shift) {
                        let mut next = self.composer;
                        let done = next.push(j);
                        // A new syllable must fit.
                        let grows = self.composer.is_empty() || done.is_some();
                        if !grows || self.len() < self.max {
                            self.before.extend(done);
                            self.composer = next;
                        } else if done.is_some() {
                            // No room for the next syllable: finish this one as it
                            // would be without the consonant that moved on.
                            self.before.extend(done);
                            self.composer = Composer::default();
                        }
                    }
                } else {
                    let c = if shift {
                        l.to_ascii_uppercase()
                    } else {
                        l.to_ascii_lowercase()
                    };
                    self.insert(c);
                }
            }
            Edit::Char(c) => {
                self.commit();
                self.insert(c);
            }
            Edit::Backspace => {
                if !self.composer.backspace() {
                    self.before.pop();
                }
            }
            Edit::Delete => {
                self.commit();
                if !self.after.is_empty() {
                    self.after.remove(0);
                }
            }
            Edit::Left => {
                self.commit();
                if let Some(c) = self.before.pop() {
                    self.after.insert(0, c);
                }
            }
            Edit::Right => {
                self.commit();
                if !self.after.is_empty() {
                    let c = self.after.remove(0);
                    self.before.push(c);
                }
            }
            Edit::Home => {
                self.commit();
                self.after.insert_str(0, &self.before);
                self.before.clear();
            }
            Edit::End => {
                self.commit();
                self.before.push_str(&self.after);
                self.after.clear();
            }
            Edit::Toggle => {
                self.commit();
                self.korean = !self.korean;
            }
            Edit::Clear => {
                *self = Editor::new("", self.max, self.korean);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Type letter keys; capitals mean shift.
    fn typed(keys: &str) -> Editor {
        let mut e = Editor::new("", 20, true);
        for c in keys.chars() {
            e.edit(match c {
                ' ' => Edit::Char(' '),
                '<' => Edit::Backspace,
                c => Edit::Letter(c, c.is_ascii_uppercase()),
            });
        }
        e
    }

    #[test]
    fn composes_syllables() {
        assert_eq!(typed("gksrmf").text(), "한글");
        assert_eq!(typed("dkssudgktpdy").text(), "안녕하세요");
        // Final moves to the next vowel, clusters split.
        assert_eq!(typed("rksk").text(), "가나");
        assert_eq!(typed("ekfr").text(), "닭");
        assert_eq!(typed("ekfrl").text(), "달기");
        // Compound vowels, double consonants.
        assert_eq!(typed("rhksWk").text(), "관짜");
        assert_eq!(typed("Rhc").text(), "꽃");
        assert_eq!(typed("kk").text(), "ㅏㅏ");
        assert_eq!(typed("rr").text(), "ㄱㄱ");
        // ㄸ can not be a final.
        assert_eq!(typed("rkE").text(), "가ㄸ");
    }

    #[test]
    fn backspace_takes_one_jamo() {
        let mut e = typed("ekfr");
        for want in ["달", "다", "ㄷ", ""] {
            e.edit(Edit::Backspace);
            assert_eq!(e.text(), want);
        }
        assert_eq!(typed("rhk<").text(), "고");
        assert_eq!(typed("rk sk<<<").text(), "가");
    }

    #[test]
    fn length_and_toggle() {
        let mut e = Editor::new("", 2, true);
        for c in "gksrmfgks".chars() {
            e.edit(Edit::Letter(c, false));
        }
        assert_eq!(e.text(), "한글");
        let mut e = typed("rk");
        e.edit(Edit::Toggle);
        e.edit(Edit::Letter('A', true));
        e.edit(Edit::Letter('B', false));
        assert_eq!(e.text(), "가Ab");
        e.edit(Edit::Left);
        e.edit(Edit::Backspace);
        assert_eq!(e.text(), "가b");
        assert_eq!(key_edit("Digit1", true), Some(Edit::Char('!')));
        assert_eq!(key_edit("Space", true), Some(Edit::Toggle));
    }
}
