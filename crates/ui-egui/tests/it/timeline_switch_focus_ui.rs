//! A pointer click on a button leaves the transport keys with the Timeline: the button keeps no keyboard focus, so
//! Space plays instead of pressing it again.

use crate::support::{Drive, Launch, driver};
use filmcraft_ui_egui::dock::PanelKind;
use serde_json::json;

driver!(Driver);

impl Driver {
    /// Whether the audio track `A1` is muted, as the sequence reports it.
    fn a1_muted(&mut self) -> bool {
        let seq = self.exec("sequence.inspect", json!({}));
        seq["audio"][0]["muted"].as_bool().expect("the first audio track reports muted")
    }
}

#[test]
fn space_plays_after_a_click_on_a_track_switch() {
    let mut d = Driver::demo();
    d.harness.state_mut().ui.focused = PanelKind::Timeline;
    d.frames(2);
    let before = d.a1_muted();
    // The switch's cell spans the row; its button sits on the header's first line, beside the action buttons.
    let [x, _, w, _] = d.expect_rect("timeline.track.A1.muted");
    let [_, line, _, line_h] = d.expect_rect("timeline.track.A1.keyframes");
    d.ok("ui.click", json!({"x": x + w / 2.0, "y": line + line_h / 2.0}));
    d.frames(3);
    let after_click = d.a1_muted();
    assert_ne!(after_click, before, "the click toggles the switch");
    assert!(!d.harness.state().playback.playing);

    d.ok("ui.key", json!({"key": "Space"}));
    d.frames(3);
    assert!(d.harness.state().playback.playing, "Space plays after the click");
    assert_eq!(d.a1_muted(), after_click, "and does not press the switch again");
}

/// The same holds for a click on a clip or on a transition: Space plays and stops after it, every time.
#[test]
fn space_plays_and_stops_after_a_click_on_a_clip_or_a_transition() {
    for target in ["clip", "transition"] {
        let mut d = Driver::demo();
        d.harness.state_mut().ui.focused = PanelKind::Timeline;
        d.frames(2);
        let id = d
            .elements(&format!("timeline.{target}."))
            .iter()
            .filter_map(|e| e["id"].as_str().map(String::from))
            .find(|id| id.matches('.').count() == 2)
            .unwrap_or_else(|| panic!("the demo has a {target}"));
        let [x, y, w, h] = d.expect_rect(&id);
        d.ok("ui.click", json!({"x": x + w / 2.0, "y": y + h / 2.0}));
        d.frames(3);
        for expected in [true, false, true] {
            d.ok("ui.key", json!({"key": "Space"}));
            d.frames(4);
            assert_eq!(d.harness.state().playback.playing, expected, "Space toggles playback after a click on {id}");
        }
    }
}

/// A clicked marker keeps the keys Delete removes it with.
#[test]
fn delete_still_removes_a_clicked_marker() {
    let mut d = Driver::demo();
    d.harness.state_mut().ui.focused = PanelKind::Timeline;
    d.frames(2);
    let markers = |d: &mut Driver| d.exec("sequence.inspect", json!({}))["markers"].as_array().map_or(0, Vec::len);
    let before = markers(&mut d);
    let id = d.elements("timeline.marker.").iter().filter_map(|e| e["id"].as_str().map(String::from)).nth(1).expect("the demo has markers");
    let [x, y, w, h] = d.expect_rect(&id);
    d.ok("ui.click", json!({"x": x + w / 2.0, "y": y + h / 2.0}));
    d.frames(3);
    d.ok("ui.key", json!({"key": "Delete"}));
    d.frames(4);
    assert!(markers(&mut d) < before, "Delete removes the clicked marker");
}
