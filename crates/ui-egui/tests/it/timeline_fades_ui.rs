//! Fade grips in the upper corners of the clips.

use super::timeline_transition_move_ui::{Driver, zoomed};
use crate::support::{Drive, demo_session};
use egui::{Event, Key, Modifiers, Pos2, pos2};
use filmcraft_ui_egui::panels::timeline::fades::grips;
use serde_json::json;

/// One 96-frame clip with picture and sound, starting at frame 24.
fn open() -> Driver {
    let mut s = demo_session();
    s.execute("file.newSequence", json!({"name": "Fades", "fps": 24})).unwrap();
    let rate = s.sequence_rate();
    s.execute("timeline.place", json!({"item": 5, "time": rate.tick_of(24).0, "duration": rate.tick_of(96).0})).unwrap();
    let mut d = zoomed(s);
    d.frames(2);
    d
}

fn grip(d: &mut Driver, clip: u64, fade_in: bool) -> Pos2 {
    grips(&d.harness.ctx).into_iter().find(|g| g.0 == clip && g.1 == fade_in).expect("a grip").2
}

fn drag(d: &mut Driver, from: Pos2, by: f32) {
    d.pointer(from, None);
    d.pointer(from, Some(true));
    for step in 1..=4 {
        d.pointer(pos2(from.x + by * step as f32 / 4.0, from.y), None);
    }
    d.pointer(pos2(from.x + by, from.y), Some(false));
    d.frames(2);
}

#[test]
fn dragging_the_grips_fades_a_clip_in_and_out() {
    let mut d = open();
    let before = d.sequence();
    let clip = before.video_tracks[0].items[0].clone();
    let rate = before.settings.frame_rate;
    // 60 px a second at 24 fps: 60 px are 24 frames
    let at = grip(&mut d, clip.id.0, true);
    drag(&mut d, at, 60.0);
    let q = d.sequence();
    let fade = q.video_tracks[0].transitions[0].clone();
    assert_eq!((fade.from, fade.to, fade.start), (None, Some(clip.id), clip.start));
    assert_eq!(rate.frame_at(fade.duration), 24);
    let at = grip(&mut d, clip.id.0, false);
    drag(&mut d, at, -30.0);
    let q = d.sequence();
    let out = q.video_tracks[0].transitions.iter().find(|t| t.from == Some(clip.id)).expect("a fade out").clone();
    assert_eq!((rate.frame_at(out.duration), out.start + out.duration), (12, clip.end()));
    let after = &q.video_tracks[0].items[0];
    assert_eq!((after.start, after.duration), (clip.start, clip.duration), "the clip itself stays");
}

#[test]
fn a_fade_is_resized_removed_and_undone_in_single_steps() {
    let mut d = open();
    let clip = d.sequence().video_tracks[0].items[0].id.0;
    let rate = d.sequence().settings.frame_rate;
    let frames = |d: &mut Driver| d.sequence().video_tracks[0].transitions.first().map(|t| rate.frame_at(t.duration));
    let at = grip(&mut d, clip, true);
    drag(&mut d, at, 60.0);
    let at = grip(&mut d, clip, true);
    drag(&mut d, at, 30.0);
    assert_eq!(frames(&mut d), Some(36));
    d.exec("edit.undo", json!({}));
    assert_eq!(frames(&mut d), Some(24), "one drag is one undo step");
    d.frames(2);
    let at = grip(&mut d, clip, true);
    drag(&mut d, at, -200.0);
    assert_eq!(frames(&mut d), None, "dragged back to the edge, the fade is gone");
}

#[test]
fn sound_fades_too_and_escape_cancels() {
    let mut d = open();
    let clip = d.sequence().audio_tracks[0].items[0].id.0;
    let at = grip(&mut d, clip, false);
    d.pointer(at, None);
    d.pointer(at, Some(true));
    d.pointer(pos2(at.x - 60.0, at.y), None);
    d.harness.input_mut().events.push(Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    d.frames(1);
    d.pointer(pos2(at.x - 60.0, at.y), Some(false));
    d.frames(2);
    assert!(d.sequence().audio_tracks[0].transitions.is_empty(), "Escape leaves the clip as it was");
    let at = grip(&mut d, clip, false);
    drag(&mut d, at, -60.0);
    let q = d.sequence();
    let fade = &q.audio_tracks[0].transitions[0];
    assert_eq!((fade.from.map(|c| c.0), q.settings.frame_rate.frame_at(fade.duration)), (Some(clip), 24));
}

#[test]
fn a_press_on_a_grip_moves_nothing_and_the_edge_still_trims() {
    let mut d = open();
    let clip = d.sequence().video_tracks[0].items[0].clone();
    let at = grip(&mut d, clip.id.0, true);
    drag(&mut d, at, 0.0);
    let q = d.sequence();
    assert!(q.video_tracks[0].transitions.is_empty());
    assert_eq!(q.video_tracks[0].items[0].start, clip.start);
    assert!(d.app().session.state.selection.contains(&clip.id), "a click there still picks the clip");
    let r = d.rect(&format!("timeline.clip.{}", clip.id.0));
    drag(&mut d, pos2(r.right() - 2.0, r.top() + 8.0), -60.0);
    assert!(d.sequence().video_tracks[0].items[0].duration < clip.duration, "the edge trims as before");
}

/// Pictures for the eye, written only with FILMCRAFT_UI_SNAPSHOT_DIR set.
#[test]
fn snapshot_of_a_fade_being_dragged() {
    let mut d = open();
    let clip = d.sequence().video_tracks[0].items[0].id.0;
    let at = grip(&mut d, clip, true);
    drag(&mut d, at, 50.0);
    let sound = d.sequence().audio_tracks[0].items[0].id.0;
    let at = grip(&mut d, sound, true);
    drag(&mut d, at, 70.0);
    let at = grip(&mut d, clip, false);
    d.pointer(at, Some(true));
    d.pointer(pos2(at.x - 80.0, at.y), None);
    crate::support::save_snapshot(&mut d, 2, "fades.png");
    d.pointer(pos2(at.x - 80.0, at.y), Some(false));
}
