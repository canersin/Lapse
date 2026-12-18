//! Undo and redo for the clip editor: every edit (selection, cuts, effects, text and
//! media, crop, format, sound) is one step, taken once a drag or typing is over.

use std::time::Duration;

use crate::export::{AudioMix, CropAspect, CropRect, ExportPreset, SizeTarget};

use super::engine::PlayerState;
use super::overlays::Overlay;

/// Everything an edit can change.
#[derive(Clone, PartialEq)]
pub struct Snap {
    trim_start: Duration,
    trim_end: Duration,
    effects: crate::effects::Effects,
    overlays: Vec<Overlay>,
    crop: Option<CropRect>,
    crop_aspect: CropAspect,
    preset: ExportPreset,
    audio: AudioMix,
    size_target: SizeTarget,
}

impl Snap {
    pub fn of(s: &PlayerState) -> Snap {
        Snap {
            trim_start: s.trim_start,
            trim_end: s.trim_end,
            effects: s.export.effects.clone(),
            overlays: s.export.overlays.clone(),
            crop: s.export.crop,
            crop_aspect: s.export.crop_aspect,
            preset: s.export.preset,
            audio: s.export.audio.clone(),
            size_target: s.export.size_target,
        }
    }

    fn apply(self, s: &mut PlayerState) {
        s.trim_start = self.trim_start;
        s.trim_end = self.trim_end;
        s.export.effects = self.effects;
        if s.export.selected.is_some_and(|i| i >= self.overlays.len()) {
            s.export.selected = None;
        }
        s.export.overlays = self.overlays;
        s.export.crop = self.crop;
        s.export.crop_aspect = self.crop_aspect;
        s.export.preset = self.preset;
        s.export.audio = self.audio;
        s.export.size_target = self.size_target;
    }
}

const STEPS: usize = 100;

#[derive(Default)]
pub struct History {
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// The state after the last finished edit.
    settled: Option<Snap>,
}

impl History {
    /// Called every frame. `busy` while a drag or typing is going on, so one drag is one step.
    pub fn track(&mut self, now: Snap, busy: bool) {
        match &self.settled {
            None => self.settled = Some(now),
            Some(before) if *before != now && !busy => {
                self.undo.push(before.clone());
                if self.undo.len() > STEPS {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.settled = Some(now);
            }
            _ => {}
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, state: &mut PlayerState) {
        let now = Snap::of(state);
        // An edit still in progress counts as the newest step.
        let back = if self.settled.as_ref().is_some_and(|s| *s != now) { self.settled.clone() } else { self.undo.pop() };
        if let Some(back) = back {
            self.redo.push(now);
            self.settled = Some(back.clone());
            back.apply(state);
        }
    }

    pub fn redo(&mut self, state: &mut PlayerState) {
        if let Some(next) = self.redo.pop() {
            if let Some(now) = self.settled.take() {
                self.undo.push(now);
            }
            self.settled = Some(next.clone());
            next.apply(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(secs: u64) -> Snap {
        Snap {
            trim_start: Duration::from_secs(secs),
            trim_end: Duration::from_secs(60),
            effects: Default::default(),
            overlays: Vec::new(),
            crop: None,
            crop_aspect: CropAspect::Free,
            preset: ExportPreset::Fast,
            audio: AudioMix::default(),
            size_target: SizeTarget::DEFAULT,
        }
    }

    #[test]
    fn a_drag_is_one_step_and_redo_is_dropped_by_a_new_edit() {
        let mut h = History::default();
        h.track(snap(0), false);
        // Dragging through 1, 2, 3 and letting go at 4.
        for s in 1..4 {
            h.track(snap(s), true);
        }
        h.track(snap(4), false);
        assert_eq!(h.undo.len(), 1);
        h.track(snap(5), false);
        assert_eq!(h.undo.len(), 2);
        let back = h.undo.pop().unwrap();
        assert!(back == snap(4));
        h.redo.push(snap(5));
        h.settled = Some(back);
        h.track(snap(9), false);
        assert!(h.redo.is_empty());
    }
}
