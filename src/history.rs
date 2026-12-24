//! Undo and redo: snapshots of what changed, taken before each change.

/// The most steps kept; older ones are dropped.
pub const LIMIT: usize = 100;
/// Typing in one place within this many milliseconds of the last keystroke is the same
/// step.
pub const PAUSE_MS: u64 = 1000;

/// Snapshots of `T` to go back and forward to.
#[derive(Debug, Clone)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    /// Where typing last happened, and when.
    typing: Option<(uuid::Uuid, u64)>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
        }
    }
}

impl<T> History<T> {
    /// Records `before`, the state before a change. `typing` names the place a typing
    /// change was made in; typing in the same place without a pause adds to the last step.
    pub fn record(&mut self, before: T, typing: Option<uuid::Uuid>, now_ms: u64) {
        let same = matches!((typing, self.typing), (Some(at), Some((last, when)))
            if at == last && now_ms.saturating_sub(when) < PAUSE_MS);
        self.typing = typing.map(|at| (at, now_ms));
        if same {
            return;
        }
        self.redo.clear();
        self.undo.push(before);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
    }

    /// The state to go back to, given the current one, which Redo can return to.
    pub fn undo(&mut self, current: T) -> Option<T> {
        self.typing = None;
        let back = self.undo.pop()?;
        self.redo.push(current);
        Some(back)
    }

    /// The state to go forward to, given the current one, which Undo can return to.
    pub fn redo(&mut self, current: T) -> Option<T> {
        self.typing = None;
        let forward = self.redo.pop()?;
        self.undo.push(current);
        Some(forward)
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn steps_undo_and_redo_in_order() {
        let mut h = History::default();
        h.record(0, None, 0);
        h.record(1, None, 0);
        assert_eq!(h.undo(2), Some(1));
        assert_eq!(h.undo(1), Some(0));
        assert_eq!(h.undo(0), None);
        assert_eq!(h.redo(0), Some(1));
        assert_eq!(h.redo(1), Some(2));
        assert_eq!(h.redo(2), None);
        assert_eq!(h.undo(2), Some(1));
    }

    #[test]
    fn typing_in_one_place_is_one_step_until_a_pause_or_another_place() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut h = History::default();
        h.record("start", Some(a), 0);
        h.record("t", Some(a), 400);
        h.record("ty", Some(a), 900);
        // A pause starts a new step.
        h.record("typ", Some(a), 2000);
        // So does another place.
        h.record("type", Some(b), 2100);
        h.record("typed", None, 2200);
        assert_eq!(h.undo("now"), Some("typed"));
        assert_eq!(h.undo("typed"), Some("type"));
        assert_eq!(h.undo("type"), Some("typ"));
        assert_eq!(h.undo("typ"), Some("start"));
        assert_eq!(h.undo("start"), None);
    }

    #[test]
    fn undo_ends_a_typing_step() {
        let a = Uuid::new_v4();
        let mut h = History::default();
        h.record(0, Some(a), 0);
        assert_eq!(h.undo(1), Some(0));
        h.record(0, Some(a), 100);
        assert_eq!(h.undo(1), Some(0));
    }

    #[test]
    fn a_change_after_undo_drops_the_redo_steps() {
        let mut h = History::default();
        h.record(0, None, 0);
        h.record(1, None, 0);
        assert_eq!(h.undo(2), Some(1));
        h.record(1, None, 0);
        assert_eq!(h.redo(5), None);
        assert_eq!(h.undo(5), Some(1));
        assert_eq!(h.undo(1), Some(0));
    }

    #[test]
    fn history_stops_at_the_limit() {
        let mut h = History::default();
        for i in 0..LIMIT + 20 {
            h.record(i, None, 0);
        }
        let mut current = LIMIT + 20;
        let mut steps = 0;
        while let Some(back) = h.undo(current) {
            current = back;
            steps += 1;
        }
        assert_eq!((steps, current), (LIMIT, 20));
    }
}
