//! Fade handles: a small round grip in each upper corner of a clip. Dragging the left one to the right fades the clip
//! in, dragging the right one to the left fades it out, on video and audio tracks alike.
//!
//! A fade is an ordinary transition (Cross Dissolve, Constant Power), so projects stay readable by an unchanged
//! FilmCraft. The drag is only drawn; the release runs one engine command, which is one undo step.

use egui::{Color32, CursorIcon, Event, FontId, Key, PointerButton, Pos2, Rect, Shape, Stroke, pos2, vec2};
use filmcraft_project::{ClipId, Sequence, Track, TrackItem, TrackKind, Transition};
use filmcraft_time::{FrameRate, Tick};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::state::Tool;

/// The radius a press grabs a grip within, in points.
const REACH: f32 = 7.0;
/// The drawn radius of a grip.
const RADIUS: f32 = 4.0;
/// How far inside the clip's edge the grip of a clip with no fade stands, clear of the edge's trim zone.
const INSET: f32 = 13.0;
/// A press that travels less than this is a click on the clip under the grip.
const CLICK: f32 = 3.0;
/// The narrowest clip that shows grips.
const MIN_WIDTH: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    In,
    Out,
}

/// One grip as the last pass laid it out.
#[derive(Clone, Copy, Debug)]
struct Grip {
    clip: ClipId,
    side: Side,
    at: Pos2,
}

/// A grip being dragged. The pointer's travel moves the fade's end, so the press itself changes nothing.
#[derive(Clone, Copy, Debug)]
struct Drag {
    clip: ClipId,
    side: Side,
    from: Pos2,
    to: f32,
    moved: bool,
    released: bool,
}

/// Takes a press on a grip out of the window's input before the timeline sees it, and follows it to its release.
#[derive(Default)]
pub(crate) struct FadeInput {
    viewport: Option<egui::ViewportId>,
    grips: Vec<Grip>,
    drag: Option<Drag>,
    /// The press was cancelled with Escape: its release still belongs to it.
    cancelled: bool,
}

impl FadeInput {
    fn grip_at(&self, pos: Pos2) -> Option<Grip> {
        let near = |grip: &Grip| grip.at.distance(pos);
        self.grips.iter().filter(|grip| near(grip) <= REACH).min_by(|a, b| near(a).total_cmp(&near(b))).copied()
    }

    fn take(&mut self, event: &Event) -> bool {
        match event {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers } if self.drag.is_none() && !modifiers.any() => {
                self.cancelled = false;
                let Some(grip) = self.grip_at(*pos) else { return false };
                self.drag = Some(Drag { clip: grip.clip, side: grip.side, from: *pos, to: pos.x, moved: false, released: false });
                true
            }
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => {
                if std::mem::take(&mut self.cancelled) {
                    return true;
                }
                let Some(drag) = self.drag.as_mut().filter(|drag| !drag.released) else { return false };
                drag.to = pos.x;
                drag.moved |= (pos.x - drag.from.x).abs() >= CLICK;
                drag.released = true;
                true
            }
            Event::PointerMoved(pos) => {
                if let Some(drag) = self.drag.as_mut().filter(|drag| !drag.released) {
                    drag.to = pos.x;
                    drag.moved |= (pos.x - drag.from.x).abs() >= CLICK;
                }
                false
            }
            Event::Key { key: Key::Escape, pressed: true, .. } if self.drag.is_some_and(|drag| !drag.released) => {
                self.drag = None;
                self.cancelled = true;
                true
            }
            _ => false,
        }
    }
}

impl egui::Plugin for FadeInput {
    fn debug_name(&self) -> &'static str {
        "filmcraft.timeline.fades"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.viewport != Some(input.viewport_id) {
            return;
        }
        if !input.focused {
            self.drag = self.drag.filter(|drag| drag.released);
        }
        let mut events = Vec::with_capacity(input.events.len());
        for event in std::mem::take(&mut input.events) {
            if !self.take(&event) {
                events.push(event);
            } else if let (Event::PointerButton { pressed: false, .. }, Some(drag)) = (&event, self.drag)
                && !drag.moved
            {
                // Nothing was dragged: the clip under the grip gets the click.
                self.drag = None;
                let button = |pressed| Event::PointerButton { pos: drag.from, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
                events.extend([button(true), button(false)]);
            }
        }
        input.events = events;
    }
}

/// The fade of `clip` on `side`: the transition at that edge.
fn fade_of(track: &Track, clip: ClipId, side: Side) -> Option<&Transition> {
    track.transitions.iter().find(|tr| match side {
        Side::In => tr.to == Some(clip),
        Side::Out => tr.from == Some(clip),
    })
}

/// How far the fade reaches into the clip from its edge.
fn length(it: &TrackItem, fade: Option<&Transition>, side: Side) -> Tick {
    let Some(fade) = fade else { return Tick::ZERO };
    let reach = match side {
        Side::In => fade.start + fade.duration - it.start,
        Side::Out => it.end() - fade.start,
    };
    reach.max(Tick::ZERO).min(it.duration)
}

/// The fade length a drag asks for: whole frames, from nothing to the whole clip.
fn dragged(it: &TrackItem, before: Tick, travel: Tick, side: Side, rate: FrameRate) -> Tick {
    let to = match side {
        Side::In => before + travel,
        Side::Out => before - travel,
    };
    rate.snap_nearest(to.max(Tick::ZERO).min(it.duration)).min(it.duration)
}

/// The engine command that gives the clip a fade of `to` on `side`; `None` when nothing changes.
fn command(track: &Track, it: &TrackItem, side: Side, to: Tick, rate: FrameRate) -> Option<(&'static str, Value)> {
    let fade = fade_of(track, it.id, side);
    let frames = rate.frame_at(to);
    if frames < 1 {
        return fade.map(|fade| ("sequence.removeTransition", json!({"transitions": [fade.id.0]})));
    }
    let align = if side == Side::In { "start" } else { "end" };
    let Some(fade) = fade else {
        let (command, effect) = match track.kind {
            TrackKind::Video => ("sequence.applyVideoTransition", "cross_dissolve"),
            TrackKind::Audio => ("sequence.applyAudioTransition", "constant_power"),
        };
        let edge = if side == Side::In { "in" } else { "out" };
        return Some((command, json!({"clip": it.id.0, "effect": effect, "edge": edge, "align": align, "frames": frames})));
    };
    if length(it, Some(fade), side) == to {
        return None;
    }
    if fade.from.is_some() && fade.to.is_some() {
        // A transition over a cut keeps the half in the other clip.
        let (start, end) = match side {
            Side::In => (fade.start, it.start + to),
            Side::Out => (it.end() - to, fade.start + fade.duration),
        };
        return Some(("sequence.setTransition", json!({"transition": fade.id.0, "start": start.0, "duration": (end - start).0})));
    }
    Some(("sequence.setTransition", json!({"transition": fade.id.0, "frames": frames, "align": align})))
}

fn find(seq: &Sequence, clip: ClipId) -> Option<(&Track, &TrackItem)> {
    let (track, it) = seq.find_item(clip)?;
    Some((seq.track(track)?, it))
}

fn tip(side: Side, seconds: f64) -> String {
    let german = crate::i18n::code(crate::i18n::lang()).starts_with("de");
    match (german, side) {
        (true, Side::In) => format!("Einblenden {seconds:.1} s").replace('.', ","),
        (true, Side::Out) => format!("Ausblenden {seconds:.1} s").replace('.', ","),
        (false, Side::In) => format!("Fade in {seconds:.1} s"),
        (false, Side::Out) => format!("Fade out {seconds:.1} s"),
    }
}

/// Draws the grips over the timeline just shown in `rect` and applies a finished drag.
pub(super) fn show(app: &mut FilmcraftApp, ui: &egui::Ui, rect: Rect, seq: &Sequence) {
    let ctx = ui.ctx().clone();
    let input = ctx.plugin_or_default::<FadeInput>();
    let drag = {
        let mut input = input.lock();
        input.grips.clear();
        input.viewport = Some(ctx.viewport_id());
        input.drag
    };
    let editing = app.ui.tool == Tool::Selection && !app.control_input_only && !app.tl.preview.is_running();
    let Some(axis) = app.tl.axis.clone().filter(|_| editing) else {
        input.lock().drag = None;
        return;
    };
    let rate = seq.settings.frame_rate;
    let mut wanted = None;
    if let Some(drag) = drag {
        let found = find(seq, drag.clip).filter(|(track, _)| !track.locked);
        wanted = found.map(|(track, it)| {
            let before = length(it, fade_of(track, it.id, drag.side), drag.side);
            let travel = axis.tick_at(drag.to, 0.0) - axis.tick_at(drag.from.x, 0.0);
            (drag, if drag.moved { dragged(it, before, travel, drag.side, rate) } else { before })
        });
        if drag.released || wanted.is_none() {
            input.lock().drag = None;
        }
    }

    let hover = ctx.pointer_hover_pos();
    let mut grips = Vec::new();
    let mut label = None;
    for row in app.tl.rows.iter() {
        let Some(track) = seq.track(filmcraft_project::TrackId(row.track.0)).filter(|track| !track.locked) else { continue };
        let mut lane = row.visible.intersect(rect);
        lane.min.x = lane.min.x.max(row.lane_left);
        if !lane.is_positive() || row.rect.height() < 2.0 * REACH {
            continue;
        }
        let painter = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
        // Below the clip's name where there is room, so the name stays readable.
        let y = if row.rect.height() >= 34.0 { row.rect.min.y + 22.0 } else { row.rect.center().y };
        for it in &track.items {
            let (left, right) = (axis.x_of(it.start, row.lane_left), axis.x_of(it.end(), row.lane_left));
            if right < lane.min.x || left > lane.max.x || right - left < MIN_WIDTH {
                continue;
            }
            for side in [Side::In, Side::Out] {
                let fade = fade_of(track, it.id, side);
                let live = wanted.filter(|(drag, _)| drag.clip == it.id && drag.side == side);
                let len = live.map_or_else(|| length(it, fade, side), |(_, to)| to);
                let end = match side {
                    Side::In => axis.x_of(it.start + len, row.lane_left).max(left + INSET).min(right - RADIUS),
                    Side::Out => axis.x_of(it.end() - len, row.lane_left).min(right - INSET).max(left + RADIUS),
                };
                let edge = if side == Side::In { left } else { right };
                let one_sided = fade.is_none_or(|fade| fade.from.is_none() || fade.to.is_none());
                if len > Tick::ZERO && one_sided {
                    let (top, bottom) = (row.rect.min.y + 18.0_f32.min(row.rect.height() * 0.4), row.rect.max.y - 2.0);
                    if live.is_some() {
                        let shade = Color32::from_black_alpha(120);
                        painter.add(Shape::convex_polygon(vec![pos2(edge, top), pos2(end, top), pos2(edge, bottom)], shade, Stroke::NONE));
                    }
                    painter.line_segment([pos2(edge, bottom), pos2(end, top)], Stroke::new(1.5, Color32::WHITE));
                }
                let at = pos2(end, y);
                let near = live.is_some() || (drag.is_none() && hover.is_some_and(|p| p.distance(at) <= REACH));
                let radius = if near { RADIUS + 2.0 } else { RADIUS };
                painter.circle(at, radius, Color32::WHITE, Stroke::new(1.5, Color32::from_black_alpha(200)));
                if near {
                    ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if live.is_some() {
                    label = Some((at, tip(side, len.seconds())));
                }
                // A grip under a menu or a dialog, or scrolled out of the lane, takes no press.
                if lane.contains(at) && ctx.layer_id_at(at).is_none_or(|layer| layer == ui.layer_id()) {
                    grips.push(Grip { clip: it.id, side, at });
                }
            }
        }
    }
    input.lock().grips = grips;
    if let Some((at, text)) = label {
        let painter = ui.painter().with_clip_rect(rect);
        let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
        let size = galley.size() + vec2(12.0, 6.0);
        let min = pos2((at.x + 12.0).min(rect.max.x - size.x), (at.y - size.y - 8.0).max(rect.min.y));
        painter.rect_filled(Rect::from_min_size(min, size), 4.0, Color32::from_black_alpha(225));
        painter.galley(min + vec2(6.0, 3.0), galley, Color32::WHITE);
        ctx.request_repaint();
    }

    if let Some((drag, to)) = wanted.filter(|(drag, _)| drag.released)
        && let Some((name, params)) = find(seq, drag.clip).and_then(|(track, it)| command(track, it, drag.side, to, rate))
    {
        if let Err(error) = app.session.execute(name, params) {
            app.ui.status = error.to_string();
        }
        ctx.request_repaint();
    }
}

/// The grips the last pass laid out, for tests: (clip, whether it is the fade-in grip, position).
#[doc(hidden)]
pub fn grips(ctx: &egui::Context) -> Vec<(u64, bool, Pos2)> {
    let input = ctx.plugin_or_default::<FadeInput>();
    let input = input.lock();
    input.grips.iter().map(|grip| (grip.clip.0, grip.side == Side::In, grip.at)).collect()
}
