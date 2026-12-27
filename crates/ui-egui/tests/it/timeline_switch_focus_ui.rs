//! A pointer click on a track header switch leaves the transport keys with the Timeline: the switch keeps no keyboard
//! focus, so Space plays instead of pressing the switch again.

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
