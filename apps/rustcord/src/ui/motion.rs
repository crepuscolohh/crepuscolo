//! Opening and closing motion for everything that floats: popouts, menus,
//! tooltips, dialogs and their dimmed backdrops.
//!
//! One pass at the end of each frame ([`end_frame`]) eases in every floating
//! layer that has just appeared and, from the copy it keeps of each open
//! layer's last frame, eases out the ones that have gone. Surfaces don't opt
//! in; one whose motion Discord defines says which with [`tag`], and one that
//! is always on screen opts out with [`Motion::Still`].
//!
//! Discord's own numbers (web client, read 2026-12-01):
//! - popouts slide 10 px into place in 0.2 s, CSS `ease-out`, without fading;
//! - modals fade in while growing from 70 % in 0.2 s, ease-out quad, and
//!   leave the same way;
//! - the backdrop fades.
//!
//! The rest of the window moves by the same few rules, each answering
//! something you did or something that changed:
//! - [`hover`]: a row or button lights up and dims instead of blinking;
//! - [`glide`]: the highlight of a list slides from the old choice to the new;
//! - [`Mark::arrive`]: a page or panel eases in when what it shows changes;
//! - [`ride`]: a new message pushes the chat up instead of jumping in;
//! - [`flip`], [`enter`], [`open`]: rows that trade places slide past each
//!   other, new ones ease in, categories and folders open and shut;
//! - [`bump`]: a count that grows pops.
//!
//! Frames are only asked for while something is mid-motion. Settings → Accessibility switches it off,
//! and so does Reduced Motion.

use eframe::egui::{
    self,
    emath::TSTransform,
    epaint::{shape_transform::adjust_colors, ClippedShape},
    layers::ShapeIdx,
    Color32, LayerId, Order, Rect, Vec2,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Settings → Accessibility → "Animations".
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// A layer with more shapes than this isn't copied for a closing animation
/// (a whole settings page): it opens with motion and closes at once.
const MAX_KEPT: usize = 3000;

/// How a floating layer arrives and leaves.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    /// Chosen from the layer: a backdrop fades, a tooltip or menu fades in
    /// growing slightly.
    Auto,
    /// Discord's popout: slides in from this offset.
    Slide(Vec2),
    /// Discord's modal: fades in growing from 70 %.
    Modal,
    /// Always on screen (a floating panel, a drag ghost): left alone.
    Still,
}

/// The numbers behind a [`Motion`].
struct Spec {
    secs_in: f32,
    secs_out: f32,
    /// Size it grows from (and, for modals, shrinks back to).
    scale: f32,
    slide: Vec2,
    fade_in: bool,
    shrink_out: bool,
    quad: bool,
}

impl Spec {
    fn of(motion: Motion, order: Order, rect: Rect, screen: Rect) -> Self {
        let plain = Self { secs_in: 0.14, secs_out: 0.1, scale: 0.96, slide: Vec2::ZERO, fade_in: true, shrink_out: false, quad: false };
        match motion {
            Motion::Slide(slide) => Self { secs_in: 0.2, scale: 1.0, slide, fade_in: false, ..plain },
            Motion::Modal => Self { secs_in: 0.2, secs_out: 0.2, scale: 0.7, shrink_out: true, quad: true, ..plain },
            // A backdrop (or a page as big as the window): no growing.
            _ if rect.width() >= screen.width() * 0.9 && rect.height() >= screen.height() * 0.9 => Self { secs_in: 0.2, secs_out: 0.15, scale: 1.0, ..plain },
            _ if order == Order::Tooltip => Self { secs_in: 0.1, secs_out: 0.08, ..plain },
            _ => plain,
        }
    }

    fn ease(&self, x: f32) -> f32 {
        if self.quad {
            1.0 - (1.0 - x) * (1.0 - x)
        } else {
            ease_out(x)
        }
    }

    /// The layer `e` of the way in (1 = in place): its transform and opacity.
    fn at(&self, e: f32, rect: Rect, arriving: bool) -> (TSTransform, f32) {
        let scale = if arriving || self.shrink_out { self.scale + (1.0 - self.scale) * e } else { 1.0 };
        let slide = if arriving { self.slide * (1.0 - e) } else { Vec2::ZERO };
        let alpha = if arriving && !self.fade_in { 1.0 } else { e };
        (TSTransform::new(rect.center().to_vec2() * (1.0 - scale) + slide, scale), alpha)
    }
}

/// CSS `ease-out`: cubic-bezier(0, 0, 0.58, 1).
pub fn ease_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let bez = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
    for _ in 0..16 {
        let cx = bez(t, 0.0, 0.58);
        if (cx - x).abs() < 1e-4 {
            break;
        }
        if cx < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    bez(t, 0.0, 1.0)
}

struct Open {
    motion: Motion,
    key: u64,
    since: f64,
    rect: Rect,
    /// Its shapes as last painted, for the way out.
    last: Vec<ClippedShape>,
    pass: u64,
}

struct Ghost {
    layer: LayerId,
    motion: Motion,
    rect: Rect,
    since: f64,
    shapes: Vec<ClippedShape>,
}

#[derive(Default)]
struct State {
    open: HashMap<LayerId, Open>,
    ghosts: Vec<Ghost>,
    /// This frame's [`tag`]s.
    tags: HashMap<LayerId, (Motion, u64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn enabled() -> bool {
    ENABLED.load(Relaxed) && !super::REDUCED_MOTION.load(Relaxed)
}

/// Say how the layer `ui` paints into moves (each frame it's shown). When
/// `key` changes, it arrives again: a popout reused for someone else.
pub fn tag(ui: &egui::Ui, motion: Motion, key: u64) {
    if enabled() {
        let layer = ui.layer_id();
        STATE.with(|s| s.borrow_mut().tags.insert(layer, (motion, key)));
    }
}

/// The picture a shape draws, when it draws one.
fn texture_of(shape: &egui::Shape) -> Option<egui::TextureId> {
    let id = match shape {
        egui::Shape::Mesh(m) => m.texture_id,
        egui::Shape::Rect(r) => r.fill_texture_id,
        _ => return None,
    };
    (id != egui::TextureId::default()).then_some(id)
}

/// Leave out the pictures that are no longer `there`: a dialog's go with it,
/// while its last frame is still easing out.
fn without_gone(shape: &mut egui::Shape, there: &impl Fn(egui::TextureId) -> bool) {
    if let egui::Shape::Vec(list) = shape {
        list.iter_mut().for_each(|s| without_gone(s, there));
    } else if texture_of(shape).is_some_and(|id| !there(id)) {
        *shape = egui::Shape::Noop;
    }
}

/// Text fades by its own factor, which leaves its glyphs (and the placeholder
/// colour of those without one) alone: nothing is copied.
pub fn fade(shape: &mut egui::Shape, alpha: f32) {
    match shape {
        _ if alpha >= 1.0 => {}
        egui::Shape::Vec(list) => list.iter_mut().for_each(|s| fade(s, alpha)),
        egui::Shape::Text(t) => t.opacity_factor *= alpha,
        _ => adjust_colors(shape, move |c| *c = faded(*c, alpha)),
    }
}

/// `c` at `alpha` of its strength. Text laid out without a colour carries
/// egui's placeholder, which is swapped for the shape's own (already faded)
/// colour when drawn: changing it would paint the marker itself, in green.
fn faded(c: Color32, alpha: f32) -> Color32 {
    if c == Color32::PLACEHOLDER {
        c
    } else {
        c.gamma_multiply(alpha)
    }
}

/// Run once per frame, after everything is drawn.
pub fn end_frame(ctx: &egui::Context) {
    if !enabled() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if !s.open.is_empty() || !s.ghosts.is_empty() || !s.tags.is_empty() {
                *s = State::default();
            }
        });
        MOVES.with(|m| *m.borrow_mut() = Moves::default());
        return;
    }
    let (now, screen, pass) = (ctx.input(|i| i.time), ctx.screen_rect(), ctx.cumulative_pass_nr());
    tidy(pass);
    // Floating layers drawn this frame or the last, with where they are.
    // (Layers something else is already moving, a drag ghost, are left out.)
    let floating: Vec<(LayerId, Option<Rect>)> = ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| matches!(l.order, Order::Middle | Order::Foreground | Order::Tooltip) && !m.layer_transforms.contains_key(l))
            .map(|l| (l, m.area_rect(l.id)))
            .collect()
    });
    let textures = ctx.tex_manager();
    let there = |id: egui::TextureId| matches!(id, egui::TextureId::User(_)) || textures.read().meta(id).is_some();
    let moving = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let s = &mut *s;
        if floating.is_empty() && s.open.is_empty() && s.ghosts.is_empty() {
            s.tags.clear();
            return false;
        }
        let mut moving = false;
        ctx.graphics_mut(|g| {
            for (layer, rect) in floating {
                let Some(list) = g.get_mut(layer).filter(|l| !l.is_empty()) else { continue };
                let (motion, key) = s.tags.get(&layer).copied().unwrap_or((Motion::Auto, 0));
                if motion == Motion::Still {
                    s.open.remove(&layer);
                    continue;
                }
                let rect = rect.unwrap_or(screen);
                let open = s.open.entry(layer).or_insert_with(|| Open { motion, key, since: now, rect, last: Vec::new(), pass });
                if open.key != key {
                    open.since = now;
                }
                (open.motion, open.key, open.rect, open.pass) = (motion, key, rect, pass);
                s.ghosts.retain(|gh| gh.layer != layer);
                let count = list.next_idx().0;
                open.last.clear();
                if count <= MAX_KEPT {
                    open.last.extend(list.all_entries().cloned());
                }
                let spec = Spec::of(motion, layer.order, rect, screen);
                let x = ((now - open.since) as f32 / spec.secs_in).clamp(0.0, 1.0);
                if x < 1.0 {
                    let (transform, alpha) = spec.at(spec.ease(x), rect, true);
                    for i in 0..count {
                        list.mutate_shape(ShapeIdx(i), |c| fade(&mut c.shape, alpha));
                    }
                    list.transform(transform);
                    moving = true;
                }
            }
            // The ones that weren't drawn this frame: on their way out.
            let gone: Vec<LayerId> = s.open.iter().filter(|(_, o)| o.pass != pass).map(|(l, _)| *l).collect();
            for layer in gone {
                if let Some(o) = s.open.remove(&layer).filter(|o| !o.last.is_empty()) {
                    s.ghosts.push(Ghost { layer, motion: o.motion, rect: o.rect, since: now, shapes: o.last });
                }
            }
            s.ghosts.retain(|gh| {
                let spec = Spec::of(gh.motion, gh.layer.order, gh.rect, screen);
                let x = ((now - gh.since) as f32 / spec.secs_out).clamp(0.0, 1.0);
                if x >= 1.0 {
                    return false;
                }
                let (transform, alpha) = spec.at(1.0 - spec.ease(x), gh.rect, false);
                let list = g.entry(gh.layer);
                for c in &gh.shapes {
                    let mut shape = c.shape.clone();
                    without_gone(&mut shape, &there);
                    fade(&mut shape, alpha);
                    shape.transform(transform);
                    list.add(transform.mul_rect(c.clip_rect), shape);
                }
                moving = true;
                true
            });
        });
        s.tags.clear();
        moving
    });
    if moving {
        ctx.request_repaint();
    }
}

/// How long a hover takes, and how long things take to move.
pub const HOVER_S: f32 = 0.12;
pub const MOVE_S: f32 = 0.22;
/// How long a count pops for.
const BUMP_S: f64 = 0.32;

/// Everything on its way somewhere, by id. Whatever isn't drawn for a frame
/// is forgotten ([`end_frame`]), so a list shown again starts at rest.
#[derive(Default)]
struct Moves {
    hovers: HashMap<egui::Id, Hover>,
    glides: HashMap<egui::Id, Glide>,
    rides: HashMap<egui::Id, Ride>,
    bumps: HashMap<egui::Id, Bump>,
    pages: HashMap<egui::Id, Page>,
    rows: HashMap<egui::Id, Row>,
    seen: HashMap<egui::Id, Seen>,
}

struct Row {
    y: f32,
    from: f32,
    since: f64,
    now: f32,
    pass: u64,
}

struct Seen {
    since: f64,
    pass: u64,
}

struct Hover {
    x: f32,
    at: f64,
    pass: u64,
}

struct Glide {
    key: u64,
    /// From the new place to where it was drawn last: its corners' ways to go.
    off: (Vec2, Vec2),
    since: f64,
    drawn: Rect,
    pass: u64,
}

/// A chat's end: see `ride`.
struct Ride {
    /// The frame it was last laid out in, and what it was when that began:
    /// a frame laid out twice starts over from there.
    at: f64,
    before: Option<(u64, f32)>,
    base: (f32, f64),
    view: Vec2,
    after: Option<(u64, f32)>,
    from: f32,
    since: f64,
    now: f32,
    pass: u64,
}

struct Bump {
    count: u32,
    since: f64,
    /// It grew out of nothing (rather than from a smaller count).
    new: bool,
    pass: u64,
}

struct Page {
    key: u64,
    since: f64,
    pass: u64,
}

thread_local! {
    static MOVES: RefCell<Moves> = RefCell::new(Moves::default());
}

fn clock(ctx: &egui::Context) -> (f64, u64) {
    (ctx.input(|i| i.time) / slowed() as f64, ctx.cumulative_pass_nr())
}

/// `RUSTCORD_SLOW=10` (debug builds): everything moves ten times slower, to
/// look at it on the way.
fn slowed() -> f32 {
    static SLOW: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SLOW.get_or_init(|| if cfg!(debug_assertions) { std::env::var("RUSTCORD_SLOW").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0) } else { 1.0 })
}

/// Still there since the last frame (a frame laid out twice counts as one).
fn shown_before(pass: u64, was: u64) -> bool {
    pass.saturating_sub(was) <= 1
}

/// How lit something is (0–1) while the pointer comes and goes.
pub fn hover(ctx: &egui::Context, id: impl std::hash::Hash, on: bool) -> f32 {
    if !enabled() {
        return on as u8 as f32;
    }
    let id = egui::Id::new(id);
    MOVES.with(|m| {
        let hovers = &mut m.borrow_mut().hovers;
        // (Nearly every row, nearly always: nothing to look after.)
        if !on && !hovers.contains_key(&id) {
            return 0.0;
        }
        let (now, pass) = clock(ctx);
        let dt = ctx.input(|i| i.stable_dt).min(0.05) / slowed();
        let h = hovers.entry(id).or_insert(Hover { x: 0.0, at: f64::NEG_INFINITY, pass });
        // (Once a frame, however many times it's laid out.)
        if h.at != now {
            h.x = (h.x + if on { dt } else { -dt } / HOVER_S).clamp(0.0, 1.0);
        }
        (h.at, h.pass) = (now, pass);
        let x = h.x;
        if on && x < 1.0 || !on && x > 0.0 {
            ctx.request_repaint();
        }
        if !on && x == 0.0 {
            hovers.remove(&id);
        }
        x * x * (3.0 - 2.0 * x)
    })
}

/// `a` on the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    match t {
        t if t <= 0.0 => a,
        t if t >= 1.0 => b,
        t => a.lerp_to_gamma(b, t),
    }
}

/// Where the highlight of a list is now: on its row (`target`), or sliding
/// there from the row it was on when `key`, what's chosen, changes. It moves
/// with the list as that scrolls.
pub fn glide(ctx: &egui::Context, id: impl std::hash::Hash, key: u64, target: Rect) -> Rect {
    if !enabled() {
        return target;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let glides = &mut m.borrow_mut().glides;
        let g = glides.entry(egui::Id::new(id)).or_insert(Glide { key, off: (Vec2::ZERO, Vec2::ZERO), since: f64::NEG_INFINITY, drawn: target, pass });
        if !shown_before(pass, g.pass) {
            (g.key, g.since) = (key, f64::NEG_INFINITY);
        } else if g.key != key {
            (g.key, g.since) = (key, now);
            g.off = (g.drawn.min - target.min, g.drawn.max - target.max);
        }
        g.pass = pass;
        let left = 1.0 - out_cubic((now - g.since) as f32 / MOVE_S);
        g.drawn = if left > 0.0 {
            ctx.request_repaint();
            Rect::from_min_max(target.min + g.off.0 * left, target.max + g.off.1 * left)
        } else {
            target
        };
        g.drawn
    })
}

/// How far the end of a chat still is from its place. Messages stick to the
/// bottom, so a new one (or the message box growing) moves them all up: they
/// slide there from where they were on the frame before.
///
/// `view`: the size of what it's in (when that changes, all moves at once);
/// `last`: the last message, None while scrolled up; `top_of`: where a
/// message starts on screen.
pub fn ride(ctx: &egui::Context, id: egui::Id, view: Vec2, last: Option<u64>, top_of: impl Fn(u64) -> Option<f32>) -> f32 {
    if !enabled() {
        return 0.0;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let rides = &mut m.borrow_mut().rides;
        let new = Ride { at: now, before: None, base: (0.0, f64::NEG_INFINITY), view, after: None, from: 0.0, since: f64::NEG_INFINITY, now: 0.0, pass };
        let r = rides.entry(id).or_insert(new);
        if r.at != now {
            let still = shown_before(pass, r.pass) && r.view == view;
            (r.at, r.view) = (now, view);
            r.before = r.after.filter(|_| still);
            r.base = if still { (r.now, r.since) } else { (0.0, f64::NEG_INFINITY) };
        }
        r.pass = pass;
        // How far the message that was last has just been moved up. (More than
        // the view: a pile of messages at once, nothing to follow.)
        let moved = r.before.filter(|_| last.is_some()).and_then(|(m, was)| Some(was - top_of(m)?)).unwrap_or(0.0);
        if moved.abs() > 0.5 && moved.abs() < view.y * 0.9 {
            (r.from, r.since) = (r.base.0 + moved, now);
        } else {
            if r.since == now {
                r.from = r.base.0;
            }
            r.since = r.base.1;
        }
        r.after = last.and_then(|m| Some((m, top_of(m)?)));
        let left = 1.0 - out_cubic((now - r.since) as f32 / MOVE_S);
        r.now = if last.is_some() { r.from * left } else { 0.0 };
        if r.now != 0.0 {
            ctx.request_repaint();
        }
        r.now
    })
}

/// What `ride` last answered, before the messages are laid out again.
pub fn riding(ctx: &egui::Context, id: egui::Id) -> f32 {
    let pass = ctx.cumulative_pass_nr();
    MOVES.with(|m| m.borrow().rides.get(&id).filter(|r| shown_before(pass, r.pass)).map_or(0.0, |r| r.now))
}

/// The size of a count's badge: 1, more for a moment when the count grows.
/// Call it with 0 too, so the first one is seen to arrive.
pub fn bump(ctx: &egui::Context, id: impl std::hash::Hash, count: u32) -> f32 {
    if !enabled() {
        return 1.0;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let bumps = &mut m.borrow_mut().bumps;
        let b = bumps.entry(egui::Id::new(id)).or_insert(Bump { count, since: f64::NEG_INFINITY, new: false, pass });
        if !shown_before(pass, b.pass) {
            b.since = f64::NEG_INFINITY;
        } else if count > b.count {
            (b.since, b.new) = (now, b.count == 0);
        } else if count < b.count {
            b.since = f64::NEG_INFINITY;
        }
        (b.count, b.pass) = (count, pass);
        let x = ((now - b.since) / BUMP_S) as f32;
        if x >= 1.0 {
            return 1.0;
        }
        ctx.request_repaint();
        if b.new {
            0.5 + 0.5 * out_back(x)
        } else {
            1.0 + 0.22 * (x * std::f32::consts::PI).sin() * (1.0 - x * 0.4)
        }
    })
}

/// Fast, then gently into place.
pub fn out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Into place a little too far, and back.
fn out_back(x: f32) -> f32 {
    const C: f32 = 1.70158;
    let y = x.clamp(0.0, 1.0) - 1.0;
    1.0 + (C + 1.0) * y.powi(3) + C * y.powi(2)
}

/// `scale` about `center`.
pub fn scaled(center: egui::Pos2, scale: f32) -> TSTransform {
    TSTransform::new(center.to_vec2() * (1.0 - scale), scale)
}

/// Everything painted into a layer from here on, to move or fade as one: what
/// it holds keeps its own place in the layout, and answers the pointer there.
#[derive(Clone, Copy)]
pub struct Mark {
    layer: LayerId,
    from: usize,
}

impl Mark {
    pub fn new(ui: &egui::Ui) -> Self {
        Self::on(ui.ctx(), ui.layer_id())
    }

    pub fn on(ctx: &egui::Context, layer: LayerId) -> Self {
        Self { layer, from: ctx.graphics_mut(|g| g.entry(layer).next_idx().0) }
    }

    /// Ease in, from `from` away, whenever `key` (the page shown) changes or
    /// the page wasn't there the frame before.
    pub fn arrive(self, ctx: &egui::Context, id: impl std::hash::Hash, key: u64, from: Vec2) {
        if !enabled() {
            return;
        }
        let (now, pass) = clock(ctx);
        let x = MOVES.with(|m| {
            let pages = &mut m.borrow_mut().pages;
            let p = pages.entry(egui::Id::new(id)).or_insert(Page { key, since: now, pass });
            if p.key != key || !shown_before(pass, p.pass) {
                (p.key, p.since) = (key, now);
            }
            p.pass = pass;
            (now - p.since) as f32 / MOVE_S
        });
        if x < 1.0 {
            ctx.request_repaint();
            // (Never quite invisible: the first frame already shows it.)
            let e = out_cubic(x);
            self.place(ctx, TSTransform::from_translation(from * (1.0 - e)), 0.15 + 0.85 * e);
        }
    }

    /// Draw it all `dy` lower, inside `view`.
    pub fn slide(self, ctx: &egui::Context, dy: f32, view: Rect) {
        ctx.graphics_mut(|g| {
            let list = g.entry(self.layer);
            for i in self.from..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |c| {
                    c.shape.transform(TSTransform::from_translation(egui::vec2(0.0, dy)));
                    c.clip_rect = c.clip_rect.translate(egui::vec2(0.0, dy)).intersect(view);
                });
            }
        });
    }

    /// Draw it all moved, scaled and faded. (What it was clipped to stays put.)
    pub fn place(self, ctx: &egui::Context, transform: TSTransform, alpha: f32) {
        ctx.graphics_mut(|g| {
            let list = g.entry(self.layer);
            for i in self.from..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(i), |c| {
                    fade(&mut c.shape, alpha);
                    c.shape.transform(transform);
                });
            }
        });
    }
}

/// How lit a row or button is by the pointer.
pub fn lit(resp: &egui::Response) -> f32 {
    hover(&resp.ctx, resp.id, resp.hovered())
}

/// The same, for one that's lit for other reasons too (its menu is open).
pub fn lit_if(resp: &egui::Response, on: bool) -> f32 {
    hover(&resp.ctx, (resp.id, "lit"), on)
}

/// A colour of a row or button: `rest`, on the way to `over` under the pointer.
pub fn tint(resp: &egui::Response, rest: Color32, over: Color32) -> Color32 {
    mix(rest, over, lit(resp))
}

/// How far a row of a list still is from its place, `y` from the list's top:
/// when others go before it (or it moves up itself) it slides there.
pub fn flip(ctx: &egui::Context, id: impl std::hash::Hash, y: f32) -> f32 {
    if !enabled() {
        return 0.0;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let rows = &mut m.borrow_mut().rows;
        let r = rows.entry(egui::Id::new(id)).or_insert(Row { y, from: 0.0, since: f64::NEG_INFINITY, now: 0.0, pass });
        if !shown_before(pass, r.pass) {
            r.since = f64::NEG_INFINITY;
        } else if (r.y - y).abs() > 0.5 {
            (r.from, r.since) = (r.y - y + r.now, now);
        }
        (r.y, r.pass) = (y, pass);
        let left = 1.0 - out_cubic((now - r.since) as f32 / MOVE_S);
        r.now = r.from * left;
        if left > 0.0 {
            ctx.request_repaint();
        }
        r.now
    })
}

/// Whether this was drawn the frame before.
pub fn here(ctx: &egui::Context, id: impl std::hash::Hash) -> bool {
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let seen = &mut m.borrow_mut().seen;
        match seen.entry(egui::Id::new(id)) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(Seen { since: now, pass });
                false
            }
            // (Laid out twice, its first frame is still its first.)
            std::collections::hash_map::Entry::Occupied(mut e) => {
                e.get_mut().pass = pass;
                e.get().since != now
            }
        }
    })
}

/// How far in (0–1) something new in a list is. `new`: the list was already
/// there without it (a list that opens shows its rows at once).
pub fn enter(ctx: &egui::Context, id: impl std::hash::Hash, new: bool) -> f32 {
    if !enabled() {
        return 1.0;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let seen = &mut m.borrow_mut().seen;
        let s = seen.entry(egui::Id::new(id)).or_insert(Seen { since: if new { now } else { f64::NEG_INFINITY }, pass });
        s.pass = pass;
        let x = out_cubic((now - s.since) as f32 / MOVE_S);
        if x < 1.0 {
            ctx.request_repaint();
        }
        x
    })
}

/// How visible a picture is (0–1): it fades in if it was still loading when
/// first shown, and is simply there if it was ready.
pub fn arrived(ctx: &egui::Context, id: impl std::hash::Hash, ready: bool) -> f32 {
    if !enabled() {
        return ready as u8 as f32;
    }
    let (now, pass) = clock(ctx);
    MOVES.with(|m| {
        let seen = &mut m.borrow_mut().seen;
        let waiting = f64::INFINITY;
        let s = seen.entry(egui::Id::new(("picture", egui::Id::new(id)))).or_insert(Seen { since: if ready { f64::NEG_INFINITY } else { waiting }, pass });
        s.pass = pass;
        if !ready {
            return 0.0;
        }
        if s.since == waiting {
            s.since = now;
        }
        let x = out_cubic((now - s.since) as f32 / MOVE_S);
        if x < 1.0 {
            ctx.request_repaint();
        }
        x
    })
}

/// A size on its way to `target` (a pill, a bar).
pub fn toward(ctx: &egui::Context, id: impl std::hash::Hash, target: f32) -> f32 {
    if enabled() {
        ctx.animate_value_with_time(egui::Id::new(id), target, 0.14 * slowed())
    } else {
        target
    }
}

/// How open something is (0–1): a category, a folder, a panel. What's open
/// or shut when first shown is so at once.
pub fn open(ctx: &egui::Context, id: impl std::hash::Hash, on: bool) -> f32 {
    if !enabled() {
        return on as u8 as f32;
    }
    let x = ctx.animate_bool_with_time(egui::Id::new(id), on, MOVE_S * slowed());
    x * x * (3.0 - 2.0 * x)
}

/// The rows since `mark`, which began at `top`, take only `open` of their
/// height: the rest is cut off, and what follows moves up.
pub fn squeeze(ui: &mut egui::Ui, mark: Mark, top: f32, open: f32) {
    if open >= 1.0 {
        return;
    }
    let bottom = top + (ui.cursor().top() - top) * open;
    ui.add_space(bottom - ui.cursor().top());
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(mark.layer);
        for i in mark.from..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |c| {
                c.clip_rect.max.y = c.clip_rect.max.y.min(bottom);
                fade(&mut c.shape, open);
            });
        }
    });
}

/// The highlight behind the chosen row of a list, drawn under all of them.
pub struct Choice {
    slot: ShapeIdx,
    at: std::cell::Cell<Option<(u64, Rect)>>,
}

impl Choice {
    /// Before the rows.
    pub fn new(ui: &egui::Ui) -> Self {
        Self { slot: ui.painter().add(egui::Shape::Noop), at: Default::default() }
    }

    /// This row is the chosen one.
    pub fn is(&self, key: u64, row: Rect) {
        self.at.set(Some((key, row)));
    }

    /// After the rows. `id`: which list, so another in its place starts anew.
    pub fn paint(self, ui: &egui::Ui, id: impl std::hash::Hash, rounding: f32, fill: Color32) {
        if let Some((key, row)) = self.at.get() {
            let r = glide(ui.ctx(), id, key, row);
            ui.painter().set(self.slot, egui::Shape::rect_filled(r, rounding, fill));
        }
    }
}

/// An icon turned about its middle (`turn` in radians, clockwise).
pub fn paint_turned(painter: &egui::Painter, center: egui::Pos2, glyph: &str, font: egui::FontId, color: Color32, turn: f32) {
    let galley = painter.layout_no_wrap(glyph.into(), font, color);
    let half = galley.size() / 2.0;
    let pos = center - egui::emath::Rot2::from_angle(turn) * half;
    painter.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(turn));
}

/// Forget what wasn't drawn this frame.
fn tidy(pass: u64) {
    MOVES.with(|m| {
        let m = &mut *m.borrow_mut();
        m.hovers.retain(|_, h| shown_before(pass, h.pass));
        m.glides.retain(|_, g| shown_before(pass, g.pass));
        m.rides.retain(|_, r| shown_before(pass, r.pass));
        m.bumps.retain(|_, b| shown_before(pass, b.pass));
        m.pages.retain(|_, p| shown_before(pass, p.pass));
        m.rows.retain(|_, r| shown_before(pass, r.pass));
        m.seen.retain(|_, s| shown_before(pass, s.pass));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames 10 ms apart; each gives what `f` returned and whether another
    /// frame was asked for.
    struct Film {
        ctx: egui::Context,
        time: f64,
    }

    impl Film {
        fn new() -> Self {
            let mut film = Self { ctx: egui::Context::default(), time: 0.0 };
            // (egui asks for a few frames of its own at first.)
            for _ in 0..5 {
                film.frame(|_| ());
            }
            film
        }

        fn frame<R>(&mut self, mut f: impl FnMut(&mut egui::Ui) -> R) -> (R, Vec<ClippedShape>, bool) {
            self.time += 0.01;
            let input = egui::RawInput { time: Some(self.time), predicted_dt: 0.01, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
            let mut got = None;
            let out = self.ctx.clone().run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| got = Some(f(ui)));
                end_frame(ctx);
            });
            let again = out.viewport_output.values().any(|v| v.repaint_delay.is_zero());
            (got.unwrap(), out.shapes, again)
        }
    }

    #[test]
    fn a_hover_lights_up_and_dims_then_rests() {
        let mut film = Film::new();
        assert_eq!(film.frame(|ui| hover(ui.ctx(), "row", false)).0, 0.0);
        let up: Vec<f32> = (0..20).map(|_| film.frame(|ui| hover(ui.ctx(), "row", true)).0).collect();
        assert!(up[0] < 0.3 && up.windows(2).all(|w| w[0] <= w[1]) && up[19] == 1.0, "{up:?}");
        let (_, _, again) = film.frame(|ui| hover(ui.ctx(), "row", true));
        assert!(!again, "nothing moves: no more frames");
        let down: Vec<f32> = (0..20).map(|_| film.frame(|ui| hover(ui.ctx(), "row", false)).0).collect();
        assert!(down[0] > 0.7 && down.windows(2).all(|w| w[0] >= w[1]) && down[19] == 0.0, "{down:?}");
    }

    #[test]
    fn a_highlight_slides_to_the_new_choice_and_follows_the_scroll() {
        let row = |y: f32| Rect::from_min_size(egui::pos2(8.0, y), egui::vec2(200.0, 32.0));
        let mut film = Film::new();
        // It's there at once when the list first shows.
        assert_eq!(film.frame(|ui| glide(ui.ctx(), "list", 1, row(100.0))).0, row(100.0));
        // Scrolling moves it with its row.
        assert_eq!(film.frame(|ui| glide(ui.ctx(), "list", 1, row(60.0))).0, row(60.0));
        let path: Vec<f32> = (0..40).map(|_| film.frame(|ui| glide(ui.ctx(), "list", 2, row(200.0))).0.top()).collect();
        assert!(path[0] < 100.0 && path[8] > 100.0 && path.windows(2).all(|w| w[0] <= w[1]) && path[39] == 200.0, "{path:?}");
        // Another list in its place (nothing shown for a frame): no slide.
        film.frame(|_| ());
        assert_eq!(film.frame(|ui| glide(ui.ctx(), "list", 3, row(400.0))).0, row(400.0));
    }

    /// The chat's messages (id, top) in a view 600 tall, laid out once or twice.
    fn ride_over(film: &mut Film, passes: &[&[(u64, f32)]]) -> f32 {
        let mut pass = 0;
        film.frame(|ui| {
            let rows = passes[pass.min(passes.len() - 1)];
            pass += 1;
            if pass < passes.len() {
                ui.ctx().request_discard("taller");
            }
            // (The first pass hasn't scrolled down to the new message yet.)
            let last = (pass == passes.len()).then(|| rows.last().map(|r| r.0)).flatten();
            ride(ui.ctx(), egui::Id::new("chat"), egui::vec2(800.0, 600.0), last, |id| rows.iter().find(|r| r.0 == id).map(|r| r.1))
        })
        .0
    }

    #[test]
    fn a_new_message_slides_the_others_up() {
        let mut film = Film::new();
        let old: &[(u64, f32)] = &[(1, 500.0), (2, 550.0)];
        assert_eq!(ride_over(&mut film, &[old]), 0.0);
        assert_eq!(ride_over(&mut film, &[old]), 0.0);
        // Message 3, 50 px tall: laid out below the view, then scrolled to.
        let new: &[(u64, f32)] = &[(1, 450.0), (2, 500.0), (3, 550.0)];
        let first = ride_over(&mut film, &[&[(1, 500.0), (2, 550.0), (3, 600.0)], new]);
        assert!(first > 40.0 && first <= 50.0, "{first}");
        assert_eq!(riding(&film.ctx, egui::Id::new("chat")), first);
        let path: Vec<f32> = (0..40).map(|_| ride_over(&mut film, &[new])).collect();
        assert!(path[0] < first && path.windows(2).all(|w| w[0] >= w[1]) && path[39] == 0.0, "{path:?}");
        // Sent for good, it gets its real id: nothing moves.
        assert_eq!(ride_over(&mut film, &[&[(1, 450.0), (2, 500.0), (9, 550.0)]]), 0.0);
    }

    #[test]
    fn a_chat_scrolled_up_or_opened_or_far_behind_does_not_slide() {
        let ctx_rows: &[(u64, f32)] = &[(1, 500.0), (2, 550.0)];
        let mut film = Film::new();
        let chat = egui::Id::new("chat");
        let mut at = |last: Option<u64>, view: f32, rows: &[(u64, f32)]| {
            film.frame(|ui| ride(ui.ctx(), chat, egui::vec2(800.0, view), last, |id| rows.iter().find(|r| r.0 == id).map(|r| r.1))).0
        };
        assert_eq!(at(Some(2), 600.0, ctx_rows), 0.0);
        assert_eq!(at(None, 600.0, &[(1, 700.0), (2, 750.0)]), 0.0, "scrolled up by hand");
        assert_eq!(at(Some(2), 600.0, ctx_rows), 0.0, "and back");
        assert_eq!(at(Some(2), 500.0, &[(1, 400.0), (2, 450.0)]), 0.0, "a smaller window");
        assert_eq!(at(Some(9), 500.0, &[(2, -900.0), (9, 450.0)]), 0.0, "a page's worth of new ones");
    }

    #[test]
    fn sliding_messages_stay_inside_the_chat() {
        let view = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(800.0, 500.0));
        let mut film = Film::new();
        let (_, shapes, _) = film.frame(|ui| {
            let mark = Mark::new(ui);
            // A row's own clip goes along with it, the chat's doesn't.
            let row = Rect::from_min_size(egui::pos2(0.0, 60.0), egui::vec2(800.0, 50.0));
            ui.painter().with_clip_rect(row).rect_filled(row, 0.0, Color32::RED);
            mark.slide(ui.ctx(), 30.0, view);
        });
        let row = shapes.iter().find(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == Color32::RED)).unwrap();
        assert_eq!(row.shape.visual_bounding_rect().y_range(), egui::Rangef::new(90.0, 140.0));
        assert_eq!(row.clip_rect.y_range(), egui::Rangef::new(100.0, 140.0));
    }

    #[test]
    fn a_count_pops_when_it_grows_only() {
        let mut film = Film::new();
        assert_eq!(film.frame(|ui| bump(ui.ctx(), "badge", 3)).0, 1.0, "already there: still");
        let grew: Vec<f32> = (0..40).map(|_| film.frame(|ui| bump(ui.ctx(), "badge", 4)).0).collect();
        assert!(grew.iter().cloned().fold(0.0, f32::max) > 1.1 && grew[39] == 1.0, "{grew:?}");
        assert_eq!(film.frame(|ui| bump(ui.ctx(), "badge", 2)).0, 1.0, "read some: still");
        film.frame(|ui| bump(ui.ctx(), "badge", 0));
        let came: Vec<f32> = (0..40).map(|_| film.frame(|ui| bump(ui.ctx(), "badge", 1)).0).collect();
        assert!(came[0] < 0.8 && came[39] == 1.0, "the first one grows out of nothing: {came:?}");
    }

    #[test]
    fn a_page_eases_in_when_it_changes_and_the_rest_stays() {
        let mut film = Film::new();
        let mut show = |page: u64| {
            film.frame(|ui| {
                ui.painter().rect_filled(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(10.0, 10.0)), 0.0, Color32::RED);
                let mark = Mark::new(ui);
                ui.painter().rect_filled(Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(10.0, 10.0)), 0.0, Color32::BLUE);
                mark.arrive(ui.ctx(), "page", page, egui::vec2(0.0, 8.0));
            })
        };
        let boxes = |shapes: &[ClippedShape]| -> Vec<(f32, Color32)> {
            shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { (r.fill != Color32::TRANSPARENT).then_some((r.rect.top(), r.fill)) } else { None }).collect()
        };
        for _ in 0..40 {
            show(1);
        }
        assert_eq!(boxes(&show(1).1), [(0.0, Color32::RED), (100.0, Color32::BLUE)], "at rest");
        let (_, shapes, again) = show(2);
        let now = boxes(&shapes);
        assert_eq!(now[0], (0.0, Color32::RED), "what's outside the page doesn't move");
        assert!(now[1].0 > 104.0 && now[1].1.a() < 100 && again, "{now:?}");
        for _ in 0..40 {
            show(2);
        }
        let (_, shapes, again) = show(2);
        assert_eq!(boxes(&shapes)[1], (100.0, Color32::BLUE));
        assert!(!again, "it came to rest");
    }

    #[test]
    fn a_row_slides_to_its_new_place() {
        let mut film = Film::new();
        assert_eq!(film.frame(|ui| flip(ui.ctx(), "dm", 88.0)).0, 0.0);
        let path: Vec<f32> = (0..40).map(|_| film.frame(|ui| flip(ui.ctx(), "dm", 0.0)).0).collect();
        assert!(path[0] > 70.0 && path.windows(2).all(|w| w[0] >= w[1]) && path[39] == 0.0, "{path:?}");
        film.frame(|_| ());
        assert_eq!(film.frame(|ui| flip(ui.ctx(), "dm", 44.0)).0, 0.0, "the list wasn't there");
    }

    #[test]
    fn only_who_joins_an_open_list_eases_in() {
        let mut film = Film::new();
        let mut list = |people: &[u32]| {
            film.frame(|ui| {
                let new = here(ui.ctx(), "voice");
                people.iter().map(|p| enter(ui.ctx(), ("voice", p), new)).collect::<Vec<f32>>()
            })
            .0
        };
        assert_eq!(list(&[1, 2]), [1.0, 1.0]);
        let first = list(&[1, 2, 3]);
        assert!(first[..2] == [1.0, 1.0] && first[2] < 0.2, "{first:?}");
        for _ in 0..40 {
            list(&[1, 2, 3]);
        }
        assert_eq!(list(&[1, 2, 3]), [1.0; 3]);
    }

    #[test]
    fn a_picture_that_was_loading_fades_in() {
        let mut film = Film::new();
        assert_eq!(film.frame(|ui| arrived(ui.ctx(), "ready", true)).0, 1.0);
        assert_eq!(film.frame(|ui| arrived(ui.ctx(), "slow", false)).0, 0.0);
        assert_eq!(film.frame(|ui| arrived(ui.ctx(), "slow", false)).0, 0.0);
        let path: Vec<f32> = (0..40).map(|_| film.frame(|ui| arrived(ui.ctx(), "slow", true)).0).collect();
        assert!(path[0] < 0.2 && path.windows(2).all(|w| w[0] <= w[1]) && path[39] == 1.0, "{path:?}");
    }

    #[test]
    fn a_closing_category_gives_its_room_back() {
        let mut film = Film::new();
        let row = |ui: &mut egui::Ui, open: f32| {
            let (mark, top) = (Mark::new(ui), ui.cursor().top());
            let (r, _) = ui.allocate_exact_size(egui::vec2(100.0, 40.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 0.0, Color32::RED);
            squeeze(ui, mark, top, open);
            ui.cursor().top() - top
        };
        let mut at = |open: f32| {
            film.frame(|ui| {
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
                ui.spacing_mut().item_spacing.y = 0.0;
                row(&mut ui, open)
            })
        };
        assert_eq!(at(1.0).0, 40.0);
        let (took, shapes, _) = at(0.25);
        assert_eq!(took, 10.0);
        let red = shapes.iter().find(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill.r() > 0)).unwrap();
        assert_eq!(red.clip_rect.height(), 10.0, "the rest of the row is cut off");
    }

    #[test]
    fn a_category_opens_little_by_little() {
        let mut film = Film::new();
        assert_eq!(film.frame(|ui| open(ui.ctx(), "text", true)).0, 1.0);
        let path: Vec<f32> = (0..40).map(|_| film.frame(|ui| open(ui.ctx(), "text", false)).0).collect();
        assert!(path[2] > 0.5 && path[39] == 0.0 && path.windows(2).all(|w| w[0] >= w[1]), "{path:?}");
    }

    #[test]
    fn the_chosen_row_is_lit_from_below() {
        let mut film = Film::new();
        let mut fills = |chosen: Option<u64>| -> Vec<Color32> {
            let (_, shapes, _) = film.frame(|ui| {
                let list = Choice::new(ui);
                for k in 0..3u64 {
                    let r = Rect::from_min_size(egui::pos2(0.0, k as f32 * 40.0), egui::vec2(100.0, 32.0));
                    if chosen == Some(k) {
                        list.is(k, r);
                    }
                    ui.painter().rect_filled(r, 0.0, Color32::RED);
                }
                list.paint(ui, "channels", 8.0, Color32::BLUE);
            });
            shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { (r.fill != Color32::TRANSPARENT).then_some(r.fill) } else { None }).collect()
        };
        assert_eq!(fills(Some(2)), [Color32::BLUE, Color32::RED, Color32::RED, Color32::RED]);
        assert_eq!(fills(None), [Color32::RED; 3]);
    }

    #[test]
    fn colours_mix_from_one_to_the_other() {
        assert_eq!(mix(Color32::TRANSPARENT, Color32::WHITE, 0.0), Color32::TRANSPARENT);
        assert_eq!(mix(Color32::TRANSPARENT, Color32::WHITE, 1.0), Color32::WHITE);
        let half = mix(Color32::BLACK, Color32::WHITE, 0.5);
        assert!((126..=129).contains(&half.r()) && half.a() == 255, "{half:?}");
    }

    #[test]
    fn ease_out_matches_css() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        // cubic-bezier(0, 0, 0.58, 1) at x = 0.5 is 0.6845 (Chrome).
        assert!((ease_out(0.5) - 0.6845).abs() < 0.005, "{}", ease_out(0.5));
        assert!(ease_out(0.25) < ease_out(0.5) && ease_out(0.5) < ease_out(0.75));
    }

    #[test]
    fn fading_keeps_uncoloured_text_uncoloured() {
        // A label painted with `painter.galley(pos, galley, colour)`: its
        // glyphs hold the placeholder until they're drawn.
        let ctx = egui::Context::default();
        let mut galley = None;
        let _ = ctx.run(Default::default(), |ctx| {
            galley = Some(ctx.fonts(|f| f.layout_no_wrap("Activity".into(), egui::FontId::default(), Color32::PLACEHOLDER)));
        });
        let mut shape = egui::Shape::galley(egui::Pos2::ZERO, galley.unwrap(), Color32::WHITE);
        fade(&mut shape, 0.5);
        let egui::Shape::Text(text) = &shape else { panic!("a text shape") };
        assert_eq!((text.opacity_factor, text.fallback_color), (0.5, Color32::WHITE));
        let glyphs: Vec<Color32> = text.galley.rows.iter().flat_map(|r| r.visuals.mesh.vertices.iter().map(|v| v.color)).collect();
        assert!(!glyphs.is_empty() && glyphs.iter().all(|c| *c == Color32::PLACEHOLDER), "{:?}", glyphs.first());
    }

    #[test]
    fn popout_slides_without_fading() {
        let rect = Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(300.0, 400.0));
        let spec = Spec::of(Motion::Slide(egui::vec2(10.0, 0.0)), Order::Foreground, rect, Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0)));
        let (t, alpha) = spec.at(0.0, rect, true);
        assert_eq!((t.translation, t.scaling, alpha), (egui::vec2(10.0, 0.0), 1.0, 1.0));
        let (t, _) = spec.at(1.0, rect, true);
        assert_eq!(t, TSTransform::IDENTITY);
    }

    #[test]
    fn modal_grows_from_its_centre() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let rect = Rect::from_center_size(screen.center(), egui::vec2(600.0, 400.0));
        let spec = Spec::of(Motion::Modal, Order::Foreground, rect, screen);
        let (t, alpha) = spec.at(0.0, rect, true);
        assert_eq!((t.scaling, alpha), (0.7, 0.0));
        // The centre stays where it is.
        assert!((t * rect.center() - rect.center()).length() < 0.001);
        // On the way out it shrinks back.
        assert_eq!(spec.at(0.0, rect, false).0.scaling, 0.7);
    }

    #[test]
    fn a_closing_dialog_draws_no_picture_that_is_gone() {
        // The Go Live picker: its thumbnails go with it, its last frame is
        // still easing out.
        let ctx = egui::Context::default();
        let picture = |ctx: &egui::Context| ctx.load_texture("thumb", egui::ColorImage::new([2, 2], Color32::RED), Default::default());
        let kept = picture(&ctx);
        let mut thumb = Some(picture(&ctx));
        let mut time = 0.0;
        let mut frame = |thumb: Option<&egui::TextureHandle>| {
            time += 0.02;
            let input = egui::RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), ..Default::default() };
            ctx.run(input, |ctx| {
                if let Some(thumb) = thumb {
                    egui::Area::new(egui::Id::new("picker")).order(Order::Foreground).fixed_pos(egui::pos2(100.0, 100.0)).show(ctx, |ui| {
                        ui.label("Screen Share");
                        ui.image((thumb.id(), egui::vec2(50.0, 50.0)));
                        ui.image((kept.id(), egui::vec2(50.0, 50.0)));
                    });
                }
                end_frame(ctx);
            })
        };
        for _ in 0..30 {
            frame(thumb.as_ref());
        }
        let gone = thumb.take().map(|t| t.id()).unwrap();
        let out = frame(None);
        // (The painter frees what this frame lets go of only after drawing it.)
        let free: Vec<_> = out.textures_delta.free.clone();
        let out = frame(None);
        assert!(free.contains(&gone), "the picture was let go of");
        let drawn: Vec<_> = out.shapes.iter().filter_map(|c| texture_of(&c.shape)).collect();
        assert!(!out.shapes.is_empty(), "the dialog is still easing out");
        assert!(!drawn.contains(&gone), "a freed picture was drawn");
        assert!(drawn.contains(&kept.id()), "the others stay");
    }
}
