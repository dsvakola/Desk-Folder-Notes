//! The list of panes: which Explorer window has which, and which are kept ready-made.
//!
//! Building a pane means building a web view. That takes a few tenths of a second, and seconds
//! while the computer is busy. So a hidden one, its page loaded, always waits for the next
//! Explorer window that shows a folder with notes.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const PREFIX: &str = "pane-";
/// Most ready-made panes that are kept. With two, somebody who opens one window after another
/// never waits for a pane to be built.
const SPARE_MAX: usize = 2;
/// The next ready-made pane is built when no pane has changed for this long. Building one keeps
/// the window thread busy, which would hold up a note that is just being opened.
const SPARE_AFTER: Duration = Duration::from_millis(2500);
/// When no pane has changed for this long, one ready-made pane is enough: each takes memory.
const SURPLUS_AFTER: Duration = Duration::from_secs(60);

/// Whether a window (by its label) is a pane.
pub fn is_pane(label: &str) -> bool {
    label.starts_with(PREFIX)
}

/// The pane of one Explorer window, or a ready-made one.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    pub label: String,
    /// Its window (0 while that is still being built).
    pub hwnd: isize,
    /// Folder key whose notes the pane shows.
    pub key: String,
    /// The pane's page is loaded.
    pub ready: bool,
    /// The window's visible tab has notes.
    pub visible: bool,
    /// The pane is on screen.
    pub shown: bool,
    /// A hidden pane has been told to draw this folder's notes; it is shown when that is done.
    pub drawing: Option<Instant>,
    /// Height of the strips in physical px (0 until the page reports it). The pane is only this
    /// tall, so the desktop below it stays clickable.
    pub content_h: f64,
    /// The new note in which the page has put the caret, ready for the keyboard.
    pub caret: Option<String>,
}

impl Pane {
    fn new(label: String, hwnd: isize, ready: bool) -> Self {
        Self {
            label,
            hwnd,
            key: String::new(),
            ready,
            visible: false,
            shown: false,
            drawing: None,
            content_h: 0.0,
            caret: None,
        }
    }
}

/// All panes. One that is still to be built is listed already: its page can report at any moment
/// and must be found.
#[derive(Debug, Default)]
pub struct Panes {
    /// By Explorer window.
    pub of: HashMap<isize, Pane>,
    spare: Vec<Pane>,
    /// How many were made so far; a pane is labelled with its number.
    made: u32,
}

impl Panes {
    /// The windows of all panes, the ready-made ones included.
    pub fn windows(&self) -> HashSet<isize> {
        let all = self.of.values().chain(&self.spare);
        all.map(|e| e.hwnd).filter(|h| *h != 0).collect()
    }

    /// The pane with this label, and the Explorer window it belongs to (None: a ready-made one).
    pub fn find(&mut self, label: &str) -> Option<(Option<isize>, &mut Pane)> {
        let given = self.of.iter_mut().map(|(h, e)| (Some(*h), e));
        given
            .chain(self.spare.iter_mut().map(|e| (None, e)))
            .find(|(_, e)| e.label == label)
    }

    /// Takes a pane off the list that could not be built.
    pub fn forget(&mut self, label: &str) {
        self.of.retain(|_, e| e.label != label);
        self.spare.retain(|e| e.label != label);
    }

    fn unbuilt(&mut self) -> Pane {
        self.made += 1;
        Pane::new(format!("{PREFIX}{}", self.made), 0, false)
    }

    /// Lists one more ready-made pane and returns its label: it is to be built.
    pub fn add_spare(&mut self) -> String {
        let pane = self.unbuilt();
        let label = pane.label.clone();
        self.spare.push(pane);
        label
    }

    /// Gives an Explorer window its pane, a ready-made one if there is any. One that is still
    /// being built or loaded will do: it is ready before a new one could be. Returns the label of
    /// a new one: it is to be built.
    pub fn give(&mut self, explorer: isize) -> Option<String> {
        let best =
            (0..self.spare.len()).max_by_key(|i| (self.spare[*i].ready, self.spare[*i].hwnd != 0));
        if let Some(i) = best {
            let pane = self.spare.remove(i);
            self.of.insert(explorer, pane);
            return None;
        }
        let pane = self.unbuilt();
        let label = pane.label.clone();
        self.of.insert(explorer, pane);
        Some(label)
    }

    /// Takes back the panes of Explorer windows that are gone. Returns them as they were, and
    /// whether each is kept as a ready-made one; the others are to be closed.
    pub fn retire(&mut self, alive: &HashSet<isize>) -> Vec<(Pane, bool)> {
        let gone: Vec<isize> = self
            .of
            .keys()
            .copied()
            .filter(|h| !alive.contains(h))
            .collect();
        let mut back = Vec::new();
        for h in gone {
            let Some(pane) = self.of.remove(&h) else {
                continue;
            };
            let keep = self.spare.len() < SPARE_MAX;
            if keep {
                self.spare
                    .push(Pane::new(pane.label.clone(), pane.hwnd, pane.ready));
            }
            back.push((pane, keep));
        }
        back
    }

    /// After how much calm the ready-made panes need looking after, if they do: there has to be
    /// one, and while nothing happens one is enough.
    pub fn upkeep(&self) -> Option<Duration> {
        match self.spare.len() {
            0 => Some(SPARE_AFTER),
            1 => None,
            _ => Some(SURPLUS_AFTER),
        }
    }

    /// Takes a ready-made pane off the list that is one too many: it is to be closed.
    pub fn surplus(&mut self) -> Option<Pane> {
        (self.spare.len() > 1).then(|| self.spare.remove(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window of a pane has been built and its page has loaded.
    fn built(p: &mut Panes, label: &str, hwnd: isize) {
        let (_, e) = p.find(label).unwrap();
        e.hwnd = hwnd;
        e.ready = true;
    }

    fn alive(list: &[isize]) -> HashSet<isize> {
        list.iter().copied().collect()
    }

    #[test]
    fn a_window_gets_the_ready_made_pane() {
        let mut p = Panes::default();
        assert_eq!(p.upkeep(), Some(SPARE_AFTER));
        let first = p.add_spare();
        assert_eq!(p.upkeep(), None);
        built(&mut p, &first, 100);
        assert_eq!(p.give(1), None);
        assert_eq!(p.of[&1].label, first);
        assert!(p.of[&1].ready);
        // Another one is to be made for the next window.
        assert_eq!(p.upkeep(), Some(SPARE_AFTER));
        // With none at hand a new one has to be built.
        let second = p.give(2).unwrap();
        assert_ne!(first, second);
        assert_eq!(p.of[&2].label, second);
    }

    #[test]
    fn a_pane_that_is_still_being_built_is_given_as_well() {
        let mut p = Panes::default();
        let label = p.add_spare();
        assert_eq!(p.give(1), None);
        // Its window and its page report afterwards, and are found at the new place.
        built(&mut p, &label, 100);
        assert_eq!((p.of[&1].hwnd, p.of[&1].ready), (100, true));
        assert_eq!(p.find(&label).unwrap().0, Some(1));
    }

    #[test]
    fn a_loaded_pane_goes_before_one_that_is_being_built() {
        let mut p = Panes::default();
        let a = p.add_spare();
        let b = p.add_spare();
        let c = p.add_spare();
        built(&mut p, &b, 200);
        p.find(&c).unwrap().1.hwnd = 300;
        p.give(1);
        p.give(2);
        p.give(3);
        assert_eq!(p.of[&1].label, b);
        assert_eq!(p.of[&2].label, c);
        assert_eq!(p.of[&3].label, a);
    }

    #[test]
    fn opening_and_closing_one_window_builds_no_more_than_two_panes() {
        let mut p = Panes::default();
        let mut made = vec![p.add_spare()];
        for _ in 0..20 {
            made.extend(p.give(1));
            if p.upkeep() == Some(SPARE_AFTER) {
                made.push(p.add_spare());
            }
            let back = p.retire(&alive(&[]));
            assert!(back.iter().all(|(_, kept)| *kept));
        }
        assert_eq!(made.len(), 2);
    }

    #[test]
    fn the_panes_of_closed_windows_are_kept_or_closed() {
        let mut p = Panes::default();
        for h in 1..=4 {
            let label = p.give(h).unwrap();
            built(&mut p, &label, h * 100);
            let e = p.of.get_mut(&h).unwrap();
            e.key = "e:\\files".into();
            e.visible = true;
            e.shown = true;
            e.caret = Some("n".into());
        }
        let back = p.retire(&alive(&[1]));
        assert_eq!(back.len(), 3);
        assert_eq!(back.iter().filter(|(_, kept)| *kept).count(), SPARE_MAX);
        assert_eq!(p.of.len(), 1);
        // Those that are kept hold nothing of the folder they were at.
        for (pane, _) in back.iter().filter(|(_, kept)| *kept) {
            let (window, now) = p.find(&pane.label).unwrap();
            assert_eq!(window, None);
            assert_eq!(*now, Pane::new(pane.label.clone(), pane.hwnd, true));
        }
        // After a while one of them is enough.
        assert_eq!(p.upkeep(), Some(SURPLUS_AFTER));
        assert!(p.surplus().is_some());
        assert_eq!(p.upkeep(), None);
        assert!(p.surplus().is_none());
    }

    #[test]
    fn a_pane_that_cannot_be_built_is_forgotten() {
        let mut p = Panes::default();
        let a = p.add_spare();
        p.forget(&a);
        assert_eq!(p.upkeep(), Some(SPARE_AFTER));
        let b = p.give(1).unwrap();
        p.forget(&b);
        assert!(p.of.is_empty());
        assert!(p.find(&b).is_none());
    }

    #[test]
    fn the_windows_of_all_panes_are_known() {
        let mut p = Panes::default();
        let a = p.give(1).unwrap();
        built(&mut p, &a, 100);
        let b = p.add_spare();
        assert_eq!(p.windows(), alive(&[100]));
        built(&mut p, &b, 200);
        assert_eq!(p.windows(), alive(&[100, 200]));
        assert!(is_pane(&a) && !is_pane("main"));
    }
}
