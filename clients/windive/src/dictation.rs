//! A running dictation: carries out what dictate.rs understood, in Word and
//! mails through their object model, in every other app with the keyboard.

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};

use crate::act;
use crate::com::Res;
use crate::dictate::{self, Change, List, Op, Style, What};
use crate::word::{self, Doc};

/// Counts the user's own keys and clicks: after one the cursor may be
/// anywhere, and what was typed before can no longer be corrected blindly.
pub static USER_ACTED: AtomicU32 = AtomicU32::new(0);

/// What a dictation needs from the window around it.
pub struct Ctx<'a> {
    pub out: &'a dyn Fn(String),
    pub say: &'a dyn Fn(&str),
    /// A question answered with yes or no; the first line is spoken.
    pub ask: &'a dyn Fn(&str) -> bool,
    /// The text model.
    pub think: &'a dyn Fn(&str) -> Result<String, String>,
}

#[derive(PartialEq, Debug)]
pub enum Next {
    Go,
    End,
}

enum Sink {
    Word(Box<Doc>),
    Keys(Keys),
}

/// The last utterance, if it was plain text: heard again together with the
/// next one, its end may change ("wir kommen am" + "Montag um drei").
struct Last {
    start: i32,
    end: i32,
    text: String,
}

pub struct Session {
    sink: Sink,
    pieces: Vec<(i32, i32, String)>,
    last: Option<Last>,
    paused: bool,
}

impl Session {
    /// Into the window `top`.
    pub fn new(top: HWND) -> Session {
        let sink = match Doc::in_window(top) {
            Some(d) => Sink::Word(Box::new(d)),
            None => Sink::Keys(Keys::new(top)),
        };
        Self::with(sink)
    }

    pub fn in_doc(d: Doc) -> Session {
        Self::with(Sink::Word(Box::new(d)))
    }

    fn with(sink: Sink) -> Session {
        Session {
            sink,
            pieces: Vec::new(),
            last: None,
            paused: false,
        }
    }

    pub fn place(&self) -> String {
        match &self.sink {
            Sink::Word(d) => d.name(),
            Sink::Keys(k) => k.app.clone(),
        }
    }

    /// What was dictated into WhatsApp and still stands there.
    pub fn chat_text(&self) -> Option<String> {
        match &self.sink {
            Sink::Keys(k) if k.stars && !k.buf.is_empty() => Some(k.buf.iter().collect()),
            _ => None,
        }
    }

    pub fn is_mail(&self) -> bool {
        matches!(&self.sink, Sink::Word(d) if d.mail)
    }

    /// An order about the whole message, in a chat or a mail.
    pub fn order(&self, text: &str) -> Option<Op> {
        match &self.sink {
            Sink::Word(d) if d.mail => dictate::message_order(text).filter(|o| *o == Op::Send),
            Sink::Keys(k) if k.chat => dictate::message_order(text),
            _ => None,
        }
    }

    fn parse(&self, text: &str) -> Vec<Op> {
        match (&self.sink, self.order(text)) {
            (_, Some(o)) => vec![o],
            (Sink::Keys(k), _) if k.chat => dictate::message_ops(text, crate::task::is_browser(&k.app.to_lowercase())),
            _ => dictate::parse(text),
        }
    }

    /// The last utterance can still be heard again with the next one.
    pub fn can_join(&self, text: &str) -> bool {
        !self.paused
            && self.order(text).is_none()
            && self
                .last
                .as_ref()
                .is_some_and(|l| dictate::continues(&l.text, text) && self.still_there(l))
    }

    #[cfg(test)]
    pub fn whole(&self) -> String {
        self.find(&What::All).map(|(s, e)| self.slice(s, e)).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn close_unsaved(self) {
        if let Sink::Word(d) = self.sink {
            d.close_unsaved();
        }
    }

    fn still_there(&self, l: &Last) -> bool {
        match &self.sink {
            Sink::Word(d) => d.at().is_ok_and(|a| a == (l.end, l.end)) && d.slice(l.start, l.end) == l.text,
            Sink::Keys(k) => k.valid() && k.buf.len() as i32 == l.end && k.slice(l.start, l.end) == l.text,
        }
    }

    /// One utterance. `joined`: the words of the last one and this one,
    /// heard together.
    pub fn say(&mut self, text: &str, joined: Option<&str>, c: &Ctx) -> Next {
        if self.paused {
            return match dictate::parse(text)[..] {
                [Op::Resume] => {
                    self.paused = false;
                    (c.out)("✎ Diktat läuft weiter.".into());
                    Next::Go
                }
                [Op::End] => Next::End,
                _ => Next::Go,
            };
        }
        if let Sink::Word(d) = &self.sink
            && !d.open()
        {
            (c.out)("Das Dokument ist nicht mehr offen, das Diktat endet.".into());
            return Next::End;
        }
        // "Die Nachricht …", a pause, "… senden": the first half was typed
        // as text and goes again.
        if let Some(l) = &self.last
            && self.order(text).is_some()
            && self.order(&format!("{} {text}", l.text)).is_some()
            && self.still_there(l)
        {
            let (s, e) = (l.start, l.end);
            self.last = None;
            self.pieces.pop();
            if let Err(e) = self.put(s, e, "") {
                (c.out)(format!("⚠ {e}"));
                return Next::Go;
            }
        }
        // "Schreibe: Na du?" gives an order; only the rest is text.
        let joins = self.can_join(text);
        let at = if joins {
            self.last.as_ref().map(|l| l.start)
        } else {
            self.cursor().ok()
        };
        let fresh = at.is_none_or(|a| self.before_at(a).trim().is_empty());
        let text = dictate::without_order(text, fresh && !joins);
        if text.is_empty() {
            return Next::Go;
        }
        let alone = self.order(text).is_some() || dictate::is_command(text);
        let whole = joined.filter(|_| joins).map(|w| dictate::without_order(w, fresh));
        (c.out)(format!("✎ {text}"));
        let step = !alone;
        if step && let Sink::Word(d) = &self.sink {
            d.begin_step();
        }
        let r = match whole {
            Some(w) => self.rewrite_last(w, c),
            None => self.run(self.parse(text), c),
        };
        if step && let Sink::Word(d) = &self.sink {
            d.end_step();
        }
        r.unwrap_or_else(|e| {
            (c.out)(format!("⚠ {e}"));
            Next::Go
        })
    }

    fn rewrite_last(&mut self, whole: &str, c: &Ctx) -> Res<Next> {
        let Some(l) = self.last.take() else {
            return self.run(self.parse(whole), c);
        };
        let ops = self.parse(whole);
        if let [Op::Text(t)] = &ops[..] {
            let before = self.before_at(l.start);
            let new = dictate::fit(&before, t);
            // Only the part that changed is written again.
            let same = l.text.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
            let from = l.start + same as i32;
            let rest: String = new.chars().skip(same).collect();
            self.put(from, l.end, &rest)?;
            let end = self.cursor()?;
            self.pieces.pop();
            self.remember(l.start, end);
            return Ok(Next::Go);
        }
        self.put(l.start, l.end, "")?;
        self.pieces.pop();
        self.run(ops, c)
    }

    fn remember(&mut self, s: i32, e: i32) {
        let text = self.slice(s, e);
        self.pieces.push((s, e, text.clone()));
        self.last = Some(Last { start: s, end: e, text });
    }

    fn run(&mut self, ops: Vec<Op>, c: &Ctx) -> Res<Next> {
        self.last = None;
        if let Sink::Keys(k) = &mut self.sink {
            k.ready()?;
        }
        let only_text = matches!(ops[..], [Op::Text(_)]);
        let mut from: Option<i32> = None;
        for op in ops {
            let writes = matches!(
                op,
                Op::Text(_) | Op::Paragraph | Op::Line | Op::Blank | Op::Gap | Op::Date
            );
            if writes && from.is_none() {
                from = Some(self.cursor()?);
            }
            if self.one(op, c)? == Next::End {
                return Ok(Next::End);
            }
        }
        if let Some(s) = from {
            let e = self.cursor()?;
            if e > s {
                self.remember(s, e);
                if !only_text {
                    self.last = None;
                }
            }
        }
        Ok(Next::Go)
    }

    fn one(&mut self, op: Op, c: &Ctx) -> Res<Next> {
        match op {
            Op::Text(t) => {
                let mut at = self.start()?;
                let mut before = self.before_at(at);
                // "Fragezeichen" after a pause: the recognizer has closed
                // the sentence already ("Na du.?").
                if ["?", "!", ".", ",", ":", ";"].contains(&t.trim())
                    && before.ends_with(['.', ',', '?', '!', ';', ':'])
                    && at > 0
                {
                    self.put(at - 1, at, "")?;
                    at -= 1;
                    before = self.before_at(at);
                }
                let t = dictate::signature(&before, &t).unwrap_or_else(|| dictate::fit(&before, &t));
                match &mut self.sink {
                    Sink::Word(d) => {
                        d.insert(&t)?;
                    }
                    Sink::Keys(k) => k.type_text(&t)?,
                }
            }
            Op::Paragraph => match &mut self.sink {
                Sink::Word(d) => d.paragraph_break()?,
                Sink::Keys(k) => k.breaks(2)?,
            },
            Op::Line => match &mut self.sink {
                Sink::Word(d) => d.line_break()?,
                Sink::Keys(k) => k.breaks(1)?,
            },
            Op::Blank => match &mut self.sink {
                Sink::Word(d) => d.blank()?,
                Sink::Keys(k) => k.breaks(if k.buf.last() == Some(&'\n') { 1 } else { 2 })?,
            },
            Op::Gap => match &mut self.sink {
                Sink::Word(d) => d.gap()?,
                Sink::Keys(k) => {
                    let have = k.buf.iter().rev().take_while(|c| **c == '\n').count();
                    if !k.buf.is_empty() && have < 2 {
                        k.breaks(2 - have)?;
                    }
                }
            },
            Op::Page => self.doc("Eine neue Seite")?.page_break()?,
            Op::Tab => match &mut self.sink {
                Sink::Word(d) => {
                    d.insert("\t")?;
                }
                // In a form Tab would leave the field.
                Sink::Keys(k) => k.type_text("    ")?,
            },
            Op::Turn(s, on) => match &mut self.sink {
                Sink::Word(d) => d.style(s, on)?,
                Sink::Keys(k) => k.turn(s, on)?,
            },
            Op::Plain => match &mut self.sink {
                Sink::Word(d) => d.plain()?,
                Sink::Keys(k) => {
                    for s in [Style::Bold, Style::Italic, Style::Underline] {
                        k.turn(s, false)?;
                    }
                }
            },
            Op::Size(n) => self.doc("Die Schriftgröße")?.size(n)?,
            Op::Place(a) => self.doc("Die Ausrichtung")?.align(a)?,
            Op::Points(l) => match &mut self.sink {
                Sink::Word(d) => d.list(l)?,
                Sink::Keys(k) => k.list = l,
            },
            Op::Heading(n) => {
                if let Sink::Word(d) = &mut self.sink {
                    d.heading(n)?;
                } else if n > 0 {
                    self.one(Op::Turn(Style::Bold, true), c)?;
                } else {
                    self.one(Op::Turn(Style::Bold, false), c)?;
                }
            }
            Op::Look(w, change) => {
                let (s, e) = self.find(&w)?;
                match &mut self.sink {
                    Sink::Word(d) => d.change(s, e, &change)?,
                    Sink::Keys(k) => k.change(s, e, &change)?,
                }
            }
            // The message: also what stood in the field before.
            Op::Delete(What::All) if matches!(&self.sink, Sink::Keys(k) if k.chat) => {
                let Sink::Keys(k) = &mut self.sink else {
                    return Ok(Next::Go);
                };
                if k.buf.len() > 400 && !(c.ask)("Soll ich den ganzen Text löschen?") {
                    return Ok(Next::Go);
                }
                if k.stars {
                    crate::whatsapp::clear_open()?;
                    k.keep();
                    k.buf.clear();
                    k.ahead.clear();
                } else {
                    k.focus()?;
                    k.replace(0, k.buf.len() as i32, "")?;
                }
                self.pieces.clear();
                (c.out)("🗑 Text gelöscht, sprich einfach neu („rückgängig“ holt ihn zurück).".into());
            }
            Op::Delete(w) => {
                let (s, e) = self.find(&w)?;
                if w == What::All && e - s > 400 && !(c.ask)("Soll ich den ganzen Text löschen?") {
                    return Ok(Next::Go);
                }
                // The space before goes with it.
                let s = if s > 0 && self.slice(s - 1, s) == " " { s - 1 } else { s };
                self.put(s, e, "")?;
                if w == What::Piece {
                    self.pieces.pop();
                }
            }
            Op::Select(w) => {
                let (s, e) = self.find(&w)?;
                match &mut self.sink {
                    Sink::Word(d) => d.select(s, e)?,
                    Sink::Keys(k) => k.select(s, e)?,
                }
            }
            Op::Replace(old, new) => match self.find(&What::Phrase(old.clone())) {
                Ok((s, e)) => {
                    let starts = self.starts_sentence(s);
                    let new = dictate::replacement(&self.slice(s, e), &new, starts);
                    self.put(s, e, &new)?;
                }
                Err(_) => return Err(format!("„{old}“ steht hier nicht, nichts geändert.")),
            },
            Op::Rewrite(new) => {
                let (s, e) = self.find(&What::Piece).or_else(|_| self.find(&What::Sentence))?;
                let new = dictate::fit(&self.before_at(s), &new);
                self.put(s, e, &new)?;
                let end = s + new.chars().count() as i32;
                self.pieces.pop();
                self.remember(s, end);
            }
            Op::Undo => {
                match &mut self.sink {
                    Sink::Word(d) => {
                        if !d.undo(true)? {
                            return Err("Es gibt nichts zurückzunehmen.".into());
                        }
                    }
                    Sink::Keys(k) => k.undo()?,
                }
                self.pieces.pop();
            }
            Op::Redo => match &mut self.sink {
                Sink::Word(d) => {
                    d.undo(false)?;
                }
                Sink::Keys(k) => {
                    act::combo(&[act::VK_CONTROL, b'Y' as u16]);
                    k.forget();
                }
            },
            Op::Date => return self.one(Op::Text(word::today()), c),
            Op::Subject(s) => {
                if self.is_mail() {
                    crate::outlook::set_subject(&s)?;
                    (c.out)(format!("Betreff: {s}"));
                } else {
                    self.one(Op::Turn(Style::Bold, true), c)?;
                    self.one(Op::Text(s), c)?;
                    self.one(Op::Turn(Style::Bold, false), c)?;
                    self.one(Op::Blank, c)?;
                }
            }
            Op::Save(name) => match &mut self.sink {
                Sink::Word(d) => {
                    let p = d.save(name.as_deref())?;
                    (c.out)(format!("💾 Gespeichert: {p}"));
                }
                Sink::Keys(_) => act::combo(&[act::VK_CONTROL, b'S' as u16]),
            },
            Op::Pdf => {
                let p = self.doc("Als PDF speichern")?.pdf()?;
                (c.out)(format!("💾 PDF gespeichert: {p}"));
            }
            Op::Print => {
                let d = self.doc("Drucken")?;
                if (c.ask)(&format!("Soll ich das Dokument drucken?\n{}", d.printer())) {
                    d.print()?;
                    (c.out)("🖨 Wird gedruckt.".into());
                }
            }
            Op::Send => {
                if self.is_mail() {
                    if crate::outlook::send_front(c)? {
                        return Ok(Next::End);
                    }
                } else if let Sink::Keys(k) = &mut self.sink
                    && k.chat
                {
                    if k.stars {
                        // Sent: whatever is said next is not for this chat.
                        return Ok(if crate::whatsapp::send_open(c)? {
                            Next::End
                        } else {
                            Next::Go
                        });
                    }
                    let text = k.slice(0, k.buf.len() as i32);
                    if (c.ask)(&format!(
                        "Soll ich die Nachricht in {} absenden?\n{}",
                        k.app,
                        short(&text)
                    )) {
                        k.focus()?;
                        act::key(act::VK_RETURN, 1);
                        k.forget();
                        (c.out)("Gesendet.".into());
                    }
                } else {
                    return Err("Senden geht nur in einer Mail oder einem Chat.".into());
                }
            }
            Op::Read(w) => {
                let (s, e) = self.find(&w)?;
                (c.say)(&self.slice(s, e).replace(['\r', '\u{b}'], "\n"));
            }
            Op::Spelling => {
                let bad = self.doc("Die Rechtschreibprüfung")?.spelling()?;
                if bad.is_empty() {
                    (c.say)("Keine Rechtschreibfehler gefunden.");
                } else {
                    let list: Vec<String> = bad
                        .iter()
                        .map(|(w, b)| {
                            if b.is_empty() {
                                format!("„{w}“")
                            } else {
                                format!("„{w}“ → {b}?")
                            }
                        })
                        .collect();
                    (c.out)(format!(
                        "Unbekannte Wörter: {}. Mit „ersetze … durch …“ oder „korrigiere den Text“ ändern.",
                        list.join(", ")
                    ));
                    (c.say)(&format!("{} unbekannte Wörter.", bad.len()));
                }
            }
            Op::Improve(w, how) => self.improve(w, &how, c)?,
            Op::ToEnd | Op::ToStart => {
                let end = op == Op::ToEnd;
                match &mut self.sink {
                    Sink::Word(d) => d.to_edge(end)?,
                    Sink::Keys(k) => {
                        act::combo(&[act::VK_CONTROL, if end { 0x23 } else { 0x24 }]);
                        k.forget();
                    }
                }
            }
            Op::Here => {
                if let Some(h) = crate::press::front_window() {
                    *self = Session::new(h);
                    (c.out)(format!("✎ Diktat jetzt in {}.", self.place()));
                }
            }
            Op::Pause => {
                self.paused = true;
                (c.out)("⏸ Diktat angehalten. „Diktat weiter“ setzt fort.".into());
            }
            Op::Resume => {}
            Op::End => return Ok(Next::End),
        }
        Ok(Next::Go)
    }

    fn improve(&mut self, w: What, how: &str, c: &Ctx) -> Res<()> {
        let (mut s, mut e) = self.find(&w)?;
        if w == What::Paragraph {
            let (from, _) = self.find(&What::All)?;
            let text: Vec<char> = self.slice(from, e).chars().collect();
            if let Some(end) = dictate::before_closing(&text, text.len()) {
                let (a, b) = dictate::locate(&w, &text, end).ok_or("Über dem Gruß steht noch kein Text.")?;
                (s, e) = (from + a as i32, from + b as i32);
            }
        }
        let old = self.slice(s, e);
        if old.trim().is_empty() {
            return Err("Da steht noch kein Text.".into());
        }
        (c.out)("… überarbeite den Text".into());
        // Paragraph by paragraph in Word, so that every one keeps its look.
        let lines: Vec<&str> = old.split('\r').collect();
        let numbered: String = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| format!("[{i}] {}\n", l.replace(['\n', '\u{b}'], " / ")))
            .collect();
        let answer = (c.think)(&format!(
            "{how}. Der Text ist absatzweise nummeriert. Gib jeden Absatz mit seiner Nummer in eckigen Klammern in \
             einer eigenen Zeile zurück, ohne Absätze zu teilen oder wegzulassen. „ / “ steht für einen Zeilenumbruch \
             und bleibt. Beginnt ein Absatz klein (nach dem Komma der Anrede), beginnt er wieder klein, außer \
             mit einem Hauptwort.\n<<<\n{numbered}>>>"
        ))?;
        let new = numbered_lines(&answer);
        let wanted = lines.iter().filter(|l| !l.trim().is_empty()).count();
        if new.len() != wanted
            || new
                .iter()
                .any(|(i, t)| t.is_empty() || lines.get(*i).is_none_or(|l| l.trim().is_empty()))
        {
            return Err("Die Überarbeitung kam unvollständig zurück, der Text bleibt, wie er war.".into());
        }
        let brk = if old.contains('\u{b}') { "\u{b}" } else { "\n" };
        // Last first: the places before stay where they are.
        let mut starts = Vec::new();
        let mut at = s;
        for l in &lines {
            starts.push(at);
            at += l.chars().count() as i32 + 1;
        }
        let mut n = 0;
        for (i, t) in new.iter().rev() {
            let t = t.replace(" / ", brk);
            let was = lines[*i];
            let t = as_begun(was, t);
            if t == was {
                continue;
            }
            // Only from the first to the last changed letter.
            let (a, b): (Vec<char>, Vec<char>) = (was.chars().collect(), t.chars().collect());
            let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
            let q = a[p..]
                .iter()
                .rev()
                .zip(b[p..].iter().rev())
                .take_while(|(x, y)| x == y)
                .count();
            let mid: String = b[p..b.len() - q].iter().collect();
            self.put(starts[*i] + p as i32, starts[*i] + (a.len() - q) as i32, &mid)?;
            n += 1;
        }
        self.pieces.clear();
        (c.out)(match n {
            0 => "✓ Nichts zu ändern.".into(),
            1 => "✓ Überarbeitet („rückgängig“ nimmt es zurück).".into(),
            n => format!("✓ {n} Absätze überarbeitet („rückgängig“ nimmt es zurück)."),
        });
        Ok(())
    }

    fn doc(&mut self, what: &str) -> Res<&mut Doc> {
        match &mut self.sink {
            Sink::Word(d) => Ok(d),
            Sink::Keys(k) => Err(format!("{what} geht nur in Word und in Mails, nicht in {}.", k.app)),
        }
    }

    fn cursor(&self) -> Res<i32> {
        match &self.sink {
            Sink::Word(d) => Ok(d.at()?.1),
            Sink::Keys(k) => Ok(k.buf.len() as i32),
        }
    }

    fn start(&self) -> Res<i32> {
        match &self.sink {
            Sink::Word(d) => Ok(d.at()?.0),
            Sink::Keys(k) => Ok(k.buf.len() as i32),
        }
    }

    fn slice(&self, s: i32, e: i32) -> String {
        match &self.sink {
            Sink::Word(d) => d.slice(s, e),
            Sink::Keys(k) => k.slice(s, e),
        }
    }

    fn before_at(&self, at: i32) -> String {
        match &self.sink {
            Sink::Word(d) => d.slice((at - 200).max(0), at),
            Sink::Keys(k) => format!("{}{}", k.ahead, k.slice(0, at)),
        }
    }

    fn starts_sentence(&self, at: i32) -> bool {
        let b = self.before_at(at);
        let b = b.trim_end_matches(' ');
        b.is_empty() || b.ends_with(['.', '!', '?', '\r', '\n', '\u{b}'])
    }

    fn put(&mut self, s: i32, e: i32, new: &str) -> Res<()> {
        match &mut self.sink {
            Sink::Word(d) => d.replace(s, e, new).map(|_| ()),
            Sink::Keys(k) => k.replace(s, e, new),
        }
    }

    fn find(&self, w: &What) -> Res<(i32, i32)> {
        let nothing = || match w {
            What::Phrase(p) => format!("„{p}“ steht hier nicht."),
            What::Selection => "Es ist nichts markiert.".into(),
            _ => "Da steht noch nichts.".to_string(),
        };
        if *w == What::Piece {
            if let Sink::Word(d) = &self.sink
                && let Ok((s, e)) = d.at()
                && s < e
            {
                return Ok((s, e));
            }
            if let Some((s, e, t)) = self.pieces.last()
                && self.slice(*s, *e) == *t
            {
                // Without the space or the empty lines before it.
                let skip = t.chars().take_while(|c| c.is_whitespace()).count() as i32;
                return Ok((s + skip.min(e - s), *e));
            }
            return self.find(&What::Sentence).map_err(|_| nothing());
        }
        match &self.sink {
            Sink::Word(d) => d.find(w),
            Sink::Keys(k) => dictate::locate(w, &k.buf, k.buf.len()).map(|(s, e)| (s as i32, e as i32)),
        }
        .ok_or_else(nothing)
    }
}

/// "wir …" after "Sehr geehrte Damen und Herren," stays small.
fn as_begun(was: &str, new: String) -> String {
    const SMALL: [&str; 12] = [
        "wir", "ich", "ihr", "es", "bitte", "hiermit", "vielen", "leider", "gerne", "da", "wie", "für",
    ];
    let first = new.split(' ').next().unwrap_or("").to_lowercase();
    if was.trim_start().starts_with(char::is_lowercase) && SMALL.contains(&first.as_str()) {
        new.replacen(new.split(' ').next().unwrap_or(""), &first, 1)
    } else {
        new
    }
}

/// "[3] text" lines back into (3, text).
fn numbered_lines(s: &str) -> Vec<(usize, String)> {
    s.lines()
        .filter_map(|l| {
            let (n, t) = l.trim().strip_prefix('[')?.split_once(']')?;
            Some((n.trim().parse().ok()?, t.trim().to_string()))
        })
        .collect()
}

pub fn short(t: &str) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 220 {
        format!("{} …", one.chars().take(220).collect::<String>())
    } else {
        one
    }
}

/// Dictating with the keyboard into any other app. `buf` is what was typed
/// here since the cursor's place was last known.
struct Keys {
    top: isize,
    app: String,
    buf: Vec<char>,
    /// The field's text before the first typed letter, where it can be read.
    ahead: String,
    acted: u32,
    /// Enter sends here: line breaks go out as Shift+Enter.
    chat: bool,
    /// A console runs a line at Enter: no line breaks at all.
    console: bool,
    /// *fett* instead of Ctrl+B.
    stars: bool,
    on: [bool; 3],
    list: List,
    undo: Vec<Vec<char>>,
}

impl Keys {
    fn new(top: HWND) -> Keys {
        let app = crate::desk::app_of(top);
        let low = app.to_lowercase();
        let title = crate::desk::title_of(top).to_lowercase();
        let is = |l: &[&str]| l.iter().any(|a| low.contains(a));
        let stars = low.contains("whatsapp") || title.contains("whatsapp");
        let mut k = Keys {
            top: top.0 as isize,
            chat: stars
                || is(&[
                    "teams",
                    "slack",
                    "discord",
                    "telegram",
                    "signal",
                    "chatgpt",
                    "claude",
                    "skype",
                    "messenger",
                ])
                || crate::task::is_browser(&low),
            console: is(&[
                "windowsterminal",
                "powershell",
                "pwsh",
                "cmd",
                "conhost",
                "putty",
                "wezterm",
                "alacritty",
            ]),
            stars,
            // Its page belongs to "msedgewebview2".
            app: if stars { "WhatsApp".into() } else { app },
            buf: Vec::new(),
            ahead: String::new(),
            acted: 0,
            on: [false; 3],
            list: List::Off,
            undo: Vec::new(),
        };
        k.forget();
        k
    }

    fn valid(&self) -> bool {
        USER_ACTED.load(Ordering::Relaxed) == self.acted
            // SAFETY: plain query.
            && unsafe { GetForegroundWindow() }.0 as isize == self.top
    }

    /// Start anew at wherever the cursor is.
    fn forget(&mut self) {
        self.buf.clear();
        self.undo.clear();
        self.acted = USER_ACTED.load(Ordering::Relaxed);
        self.ahead = crate::press::text_before_caret().unwrap_or_default();
    }

    fn focus(&self) -> Res<()> {
        let h = HWND(self.top as *mut _);
        // SAFETY: plain window calls.
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                return Err(format!("{} ist nicht mehr offen.", self.app));
            }
            if GetForegroundWindow() == h {
                return Ok(());
            }
            let _ = SetForegroundWindow(h);
            std::thread::sleep(std::time::Duration::from_millis(150));
            if GetForegroundWindow() != h {
                crate::ui::bring(&self.app);
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            if GetForegroundWindow() == h {
                Ok(())
            } else {
                Err(format!(
                    "{} ist nicht vorn, nichts geschrieben. „Diktiere hier“ schreibt im Fenster vorne weiter.",
                    self.app
                ))
            }
        }
    }

    fn ready(&mut self) -> Res<()> {
        let was_front = self.valid();
        self.focus()?;
        if !was_front {
            if USER_ACTED.load(Ordering::Relaxed) != self.acted {
                self.forget();
            }
        }
        Ok(())
    }

    fn slice(&self, s: i32, e: i32) -> String {
        let n = self.buf.len() as i32;
        let (s, e) = (s.clamp(0, n), e.clamp(0, n));
        if s >= e {
            String::new()
        } else {
            self.buf[s as usize..e as usize].iter().collect()
        }
    }

    fn keep(&mut self) {
        self.undo.push(self.buf.clone());
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
    }

    fn send(&self, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                if self.console {
                    act::type_text(" ");
                } else if self.chat {
                    act::combo(&[0x10, act::VK_RETURN]);
                } else {
                    act::key(act::VK_RETURN, 1);
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            act::type_text(line);
        }
    }

    fn type_text(&mut self, t: &str) -> Res<()> {
        self.keep();
        let mut t = t.to_string();
        if self.list != List::Off && (self.buf.is_empty() || self.buf.last() == Some(&'\n')) {
            t = format!("- {t}");
        }
        self.send(&t);
        self.buf.extend(t.chars());
        Ok(())
    }

    fn breaks(&mut self, n: usize) -> Res<()> {
        let n = if self.list != List::Off { 1 } else { n };
        self.keep();
        let t = "\n".repeat(n);
        self.send(&t);
        self.buf.extend(if self.console { " ".repeat(n) } else { t }.chars());
        Ok(())
    }

    fn turn(&mut self, s: Style, on: bool) -> Res<()> {
        let i = s as usize;
        if self.on[i] == on {
            return Ok(());
        }
        self.on[i] = on;
        if self.stars {
            let Some(m) = mark(s) else {
                return Err("WhatsApp kennt kein Unterstrichen.".into());
            };
            if on {
                // The space goes before the star, or it stays a star.
                let gap = self.buf.last().is_some_and(|c| !c.is_whitespace());
                let t = if gap { format!(" {m}") } else { m.to_string() };
                return self.raw(&t);
            }
            return self.raw(m);
        }
        act::combo(&[act::VK_CONTROL, key_of(s)]);
        Ok(())
    }

    fn raw(&mut self, t: &str) -> Res<()> {
        self.keep();
        self.send(t);
        self.buf.extend(t.chars());
        Ok(())
    }

    fn replace(&mut self, s: i32, e: i32, new: &str) -> Res<()> {
        self.keep();
        self.swap(s as usize, e as usize, new);
        Ok(())
    }

    /// Cursor to the place, delete, type, and back to the end.
    fn swap(&mut self, s: usize, e: usize, new: &str) {
        let e = e.min(self.buf.len());
        let s = s.min(e);
        let new: Vec<char> = new.replace(['\r', '\u{b}'], "\n").chars().collect();
        let same = self.buf[s..e].iter().zip(&new).take_while(|(a, b)| a == b).count();
        let (s, new) = (s + same, &new[same..]);
        let after = (self.buf.len() - e) as u32;
        act::key(act::VK_LEFT, after);
        act::key(0x08, (e - s) as u32);
        std::thread::sleep(std::time::Duration::from_millis(20));
        self.send(&new.iter().collect::<String>());
        act::key(act::VK_RIGHT, after);
        self.buf.splice(s..e, new.iter().copied());
    }

    fn select(&mut self, s: i32, e: i32) -> Res<()> {
        act::key(act::VK_LEFT, self.buf.len() as u32 - e as u32);
        for _ in s..e {
            act::combo(&[0x10, act::VK_LEFT]);
            std::thread::sleep(act::typing_gap());
        }
        // What comes next replaces it: the place is no longer known.
        self.buf.clear();
        self.undo.clear();
        Ok(())
    }

    fn change(&mut self, s: i32, e: i32, c: &Change) -> Res<()> {
        let old = self.slice(s, e);
        let new = match c {
            Change::Upper => old.to_uppercase(),
            Change::Lower => old.to_lowercase(),
            Change::Capital => dictate::capital(&old),
            Change::Small => dictate::small(&old),
            Change::Style(st, on) if self.stars => {
                let m = mark(*st).ok_or("WhatsApp kennt kein Unterstrichen.")?;
                if *on {
                    format!("{m}{}{m}", old.trim())
                } else {
                    old.replace(m, "")
                }
            }
            Change::Style(st, _) => {
                let buf = self.buf.clone();
                let after = buf.len() as u32 - e as u32;
                self.select(s, e)?;
                act::combo(&[act::VK_CONTROL, key_of(*st)]);
                act::key(act::VK_RIGHT, 1);
                act::key(act::VK_RIGHT, after);
                self.buf = buf;
                return Ok(());
            }
            _ => return Err(format!("Das geht nur in Word und in Mails, nicht in {}.", self.app)),
        };
        self.replace(s, e, &new)
    }

    fn undo(&mut self) -> Res<()> {
        let Some(was) = self.undo.pop() else {
            act::combo(&[act::VK_CONTROL, b'Z' as u16]);
            self.forget();
            return Ok(());
        };
        let same = was.iter().zip(&self.buf).take_while(|(a, b)| a == b).count();
        let rest: String = was[same..].iter().collect();
        self.swap(same, self.buf.len(), &rest);
        Ok(())
    }
}

fn mark(s: Style) -> Option<&'static str> {
    match s {
        Style::Bold => Some("*"),
        Style::Italic => Some("_"),
        Style::Underline => None,
    }
}

fn key_of(s: Style) -> u16 {
    u16::from(match s {
        Style::Bold => b'B',
        Style::Italic => b'I',
        Style::Underline => b'U',
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rewritten_paragraph_begins_as_before() {
        assert_eq!(as_begun("wir brauchen", "Wir benötigen es".into()), "wir benötigen es");
        assert_eq!(as_begun("wir brauchen", "Ware fehlt".into()), "Ware fehlt");
        assert_eq!(as_begun("Wir brauchen", "Wir benötigen es".into()), "Wir benötigen es");
    }

    #[test]
    fn numbered_paragraphs_come_back() {
        assert_eq!(
            numbered_lines("[0] Hallo,\n\n[2] wir kommen."),
            [(0, "Hallo,".to_string()), (2, "wir kommen.".to_string())]
        );
    }

    /// Orders about the message in the chat of WINDIVE_CHAT, whose field must
    /// be empty. Every question is answered with no: nothing is sent.
    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn orders_in_whatsapp() {
        crate::com::init();
        let to = std::env::var("WINDIVE_CHAT").unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let c = Ctx {
            out: &|s| println!("{s}"),
            say: &|s| println!("» {s}"),
            ask: &|q| {
                asked.borrow_mut().push(q.to_string());
                false
            },
            think: &|_| Err("no model".into()),
        };
        let page = crate::whatsapp::run(crate::mail::Chat::Open { to, dictate: true }, &c)
            .unwrap()
            .unwrap();
        assert_eq!(crate::whatsapp::draft().unwrap(), "", "a draft of the user's");
        let mut s = Session::new(page);
        let pause = || std::thread::sleep(std::time::Duration::from_millis(400));
        let now = || {
            pause();
            crate::whatsapp::draft().unwrap()
        };
        let mut seen = Vec::new();
        for said in [
            "Hallo, du Vogel!",
            "Die Nachricht senden.",
            "Sende die Nachricht ab.",
            "Die Nachricht",
            "senden.",
            "Die Nachricht löschen.",
            "Neuer Versuch. Nachricht senden.",
            "Nachricht löschen.",
        ] {
            assert_eq!(s.say(said, None, &c), Next::Go);
            seen.push(now());
        }
        crate::whatsapp::clear_open().unwrap();
        println!("{seen:#?}\n{:#?}", asked.borrow());
        let v = "Hallo, du Vogel!";
        assert_eq!(seen[..3], [v, v, v]);
        assert_eq!(seen[4..], [v, "", "Neuer Versuch.", ""]);
        assert_eq!(asked.borrow().len(), 4);
    }

    /// A whole letter into a Word of its own, on this desktop:
    /// `cargo test -- --ignored a_letter`.
    #[test]
    #[ignore = "starts Word"]
    fn a_letter_in_word() {
        let (app, doc) = Doc::on_new_instance();
        let mut s = Session::in_doc(doc);
        let c = Ctx {
            out: &|l| println!("{l}"),
            say: &|l| println!("» {l}"),
            ask: &|q| panic!("asked: {q}"),
            think: &|t| {
                assert!(t.contains("[0] "));
                let body = t.split("<<<\n").nth(1).unwrap().split(">>>").next().unwrap();
                Ok(body.replace("Lieferzeit", "Lieferfrist"))
            },
        };
        let text = |s: &Session| {
            let (a, b) = s.find(&What::All).unwrap();
            s.slice(a, b)
        };
        let mut took = Vec::new();
        for (u, joined) in [
            ("Sehr geehrte Damen und Herren.", None),
            ("Wir bedanken uns für Ihr Angebot vom", None),
            ("Montag.", Some("Wir bedanken uns für Ihr Angebot vom Montag.")),
            ("Die Lieferzeit ist fett an sehr wichtig fett aus für uns.", None),
            ("Ersetze Montag durch Dienstag.", None),
            ("Neuer Absatz.", None),
            ("Bitte senden Sie uns die Rechnung zu.", None),
            ("Mach Rechnung fett.", None),
            ("Den letzten Satz unterstreichen.", None),
            ("Das ist falsch.", None),
            ("Streich das.", None),
            ("Korrigiere den Text.", None),
            ("Mit freundlichen Grüßen, Alex Beispiel.", None),
        ] {
            let t = std::time::Instant::now();
            assert_eq!(s.say(u, joined, &c), Next::Go);
            took.push(t.elapsed().as_millis());
        }
        println!("ms: {took:?}");
        let all = text(&s);
        println!("{}", all.replace('\r', "¶\n"));
        let Sink::Word(d) = &s.sink else { unreachable!() };
        let look = |w: &str, k: &str| {
            let at = all.find(w).map(|b| all[..b].chars().count()).unwrap() as i32;
            d.look_at(at, at + w.chars().count() as i32, k)
        };
        assert!(all.starts_with("Sehr geehrte Damen und Herren,\r"), "{all}");
        assert!(
            all.contains("wir bedanken uns für Ihr Angebot vom Dienstag. Die Lieferfrist ist sehr wichtig für uns.")
        );
        assert!(all.ends_with("Mit freundlichen Grüßen\r\rAlex Beispiel"));
        assert!(!all.contains("falsch"));
        assert_eq!(look("sehr wichtig", "Bold"), -1, "bold");
        assert_eq!(look("für uns", "Bold"), 0);
        assert_eq!(look("Rechnung", "Bold"), -1);
        assert_eq!(look("Bitte senden", "Bold"), 0);
        assert_eq!(look("Bitte senden", "Underline"), 1);
        assert_eq!(look("Alex Beispiel", "Underline"), 0);
        s.say("Rückgängig", None, &c);
        assert!(!text(&s).contains("Grüßen"), "one step back");
        let Sink::Word(d) = s.sink else { unreachable!() };
        d.close_unsaved();
        let _ = app.call("Quit", &[crate::com::A::B(false)]);
    }
}
