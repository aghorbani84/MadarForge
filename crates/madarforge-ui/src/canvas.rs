//! Schematic canvas: pan, zoom, hit-testing and drawing.
//!
//! The canvas is a pure *view* of [`Schematic`]. It never stores connectivity —
//! that is derived by the model. What it owns is the screen transform (pan and
//! zoom) and the mapping between grid units and pixels.
//!
//! Rendering is deliberately allocation-light per frame: wires and pins are drawn
//! straight from the model with no intermediate scene graph, so the cost scales
//! with visible primitives only. That is what makes the "large schematic" case
//! measurable rather than a guess.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use madarforge_schematic::model::Point;

use crate::state::Workbench;
use crate::theme;

/// Pixels per grid unit at zoom 1.0.
///
/// A grid unit is roughly one millimetre on a printed sheet, and symbol pins sit
/// up to ~40 units apart, so 4 px/unit keeps a whole circuit legible on screen.
/// The value is a view constant only: the model stores grid units and never
/// depends on it.
pub const GRID_PX: f32 = 4.0;
/// Grid spacing in grid units.
pub const GRID_STEP: i32 = 10;

/// Screen transform for the canvas.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// Screen position of grid origin.
    pub origin: Pos2,
    /// Pixels per grid unit.
    pub scale: f32,
}

impl View {
    /// Project a grid point to screen space.
    pub fn to_screen(&self, point: Point) -> Pos2 {
        Pos2::new(
            self.origin.x + point.x as f32 * self.scale,
            self.origin.y + point.y as f32 * self.scale,
        )
    }

    /// Pan and zoom so that `bounds` fits inside `rect` with a small margin.
    ///
    /// Called when a schematic is first shown: a circuit whose parts sit off the
    /// top of the canvas looks broken even though the model is fine.
    pub fn fit(rect: Rect, bounds: (Point, Point)) -> (f32, Vec2) {
        let (min, max) = bounds;
        let width_units = (max.x - min.x).max(1) as f32;
        let height_units = (max.y - min.y).max(1) as f32;
        let margin = 48.0;
        let usable_w = (rect.width() - margin * 2.0).max(64.0);
        let usable_h = (rect.height() - margin * 2.0).max(64.0);
        let scale = (usable_w / width_units).min(usable_h / height_units);
        let zoom = (scale / GRID_PX).clamp(0.25, 4.0);
        let px = GRID_PX * zoom;
        // Centre the bounding box in the viewport.
        let centre_grid = Pos2::new(
            (min.x + max.x) as f32 * 0.5,
            (min.y + max.y) as f32 * 0.5,
        );
        let pan = Vec2::new(
            rect.center().x - rect.min.x - 24.0 - centre_grid.x * px,
            rect.center().y - rect.min.y - 24.0 - centre_grid.y * px,
        );
        (zoom, pan)
    }

    /// Project a screen position back to the nearest grid point.
    pub fn to_grid(&self, position: Pos2) -> Point {
        Point::new(
            ((position.x - self.origin.x) / self.scale).round() as i32,
            ((position.y - self.origin.y) / self.scale).round() as i32,
        )
    }
}

/// Interactive state of the canvas between frames.
#[derive(Debug, Default)]
pub struct CanvasState {
    /// Component currently selected, if any.
    pub selected: Option<madarforge_schematic::model::ComponentId>,
    /// Wire start point while dragging a new wire.
    pub wire_from: Option<Point>,
    /// Last pointer position in grid units.
    pub hover: Option<Point>,
}

/// Draw the canvas and handle interaction. Returns true when the model changed.
pub fn show(ui: &mut Ui, workbench: &mut Workbench, state: &mut CanvasState) -> bool {
    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = response.rect;
    painter.rect_filled(rect, 0.0, theme::BG_DEEP);

    // ---- transform -------------------------------------------------------
    if workbench.fit_request {
        if let Some(bounds) = workbench.schematic.bounds() {
            let (zoom, pan) = View::fit(rect, bounds);
            workbench.zoom = zoom;
            workbench.pan = pan;
        }
        workbench.fit_request = false;
    }
    let scale = GRID_PX * workbench.zoom;
    let view = View {
        origin: rect.min + Vec2::new(24.0, 24.0) + workbench.pan,
        scale,
    };

    // ---- interaction -----------------------------------------------------
    // Middle-drag always pans; primary-drag pans when the pan modifier is held
    // (Space is handled as a drag origin elsewhere, so use Ctrl/Command here).
    let pan_modifier = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
    if response.dragged_by(egui::PointerButton::Middle)
        || (response.dragged_by(egui::PointerButton::Primary) && pan_modifier)
    {
        workbench.pan += response.drag_delta();
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let factor = (scroll * 0.002).exp();
            workbench.zoom = (workbench.zoom * factor).clamp(0.25, 6.0);
        }
    }

    let mut changed = false;
    if let Some(pointer) = response.hover_pos() {
        state.hover = Some(view.to_grid(pointer));
    }

    if response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let grid = view.to_grid(pointer);
            match workbench.schematic.pin_at(grid) {
                Some((component, _pin)) => {
                    state.selected = Some(component);
                    // Clicking a pin starts a wire; clicking it again ends it.
                    match state.wire_from.take() {
                        None => state.wire_from = Some(grid),
                        Some(from) if from != grid => {
                            if workbench.schematic.route(from, grid).is_ok() {
                                changed = true;
                            }
                        }
                        Some(_) => {}
                    }
                }
                None => {
                    // Hit testing is a model question, not a canvas guess.
                    state.selected = workbench.schematic.component_at(view.to_grid(pointer));
                    state.wire_from = None;
                }
            }
        }
    }

    // ---- grid ------------------------------------------------------------
    let grid_stroke = Stroke::new(1.0_f32, Color32::from_rgb(24, 28, 35));
    let major_stroke = Stroke::new(1.0_f32, Color32::from_rgb(32, 38, 48));
    let first_x = view.to_grid(Pos2::new(rect.left(), rect.top())).x / GRID_STEP * GRID_STEP;
    let last_x = view.to_grid(Pos2::new(rect.right(), rect.top())).x;
    let first_y = view.to_grid(Pos2::new(rect.left(), rect.top())).y / GRID_STEP * GRID_STEP;
    let last_y = view.to_grid(Pos2::new(rect.left(), rect.bottom())).y;

    let mut x = first_x;
    while x <= last_x {
        let stroke = if x % (GRID_STEP * 5) == 0 { major_stroke } else { grid_stroke };
        let screen_x = view.to_screen(Point::new(x, 0)).x;
        painter.line_segment([Pos2::new(screen_x, rect.top()), Pos2::new(screen_x, rect.bottom())], stroke);
        x += GRID_STEP;
    }
    let mut y = first_y;
    while y <= last_y {
        let stroke = if y % (GRID_STEP * 5) == 0 { major_stroke } else { grid_stroke };
        let screen_y = view.to_screen(Point::new(0, y)).y;
        painter.line_segment([Pos2::new(rect.left(), screen_y), Pos2::new(rect.right(), screen_y)], stroke);
        y += GRID_STEP;
    }

    // ---- wires -----------------------------------------------------------
    // Wires first, symbols on top: a wire that runs behind a body must look
    // like it passes behind it, not through it. This is the usual EDA order.
    for wire in workbench.schematic.wires() {
        let [a, b] = wire.endpoints();
        painter.line_segment(
            [view.to_screen(a), view.to_screen(b)],
            Stroke::new(1.8_f32, theme::SIGNAL),
        );
    }
    for junction in workbench.schematic.junctions() {
        painter.circle_filled(view.to_screen(junction.position), 3.0, theme::SIGNAL);
    }

    // ---- components ------------------------------------------------------
    for component in workbench.schematic.components() {
        let selected = state.selected == Some(component.id);
        draw_component(&painter, &view, component, selected);
    }

    // ---- wire preview ----------------------------------------------------
    if let (Some(from), Some(to)) = (state.wire_from, state.hover) {
        painter.line_segment(
            [view.to_screen(from), view.to_screen(to)],
            Stroke::new(1.2_f32, theme::ACCENT.gamma_multiply(0.7)),
        );
        painter.circle_filled(view.to_screen(from), 3.5, theme::ACCENT);
    }

    // ---- overlay ---------------------------------------------------------
    let hint = format!(
        "zoom {:.0}%  ·  {} components  ·  {} wires  ·  middle-drag or ctrl+drag to pan, wheel to zoom",
        workbench.zoom * 100.0,
        workbench.schematic.component_count(),
        workbench.schematic.wires().count()
    );
    painter.text(
        rect.right_bottom() + Vec2::new(-12.0, -10.0),
        egui::Align2::RIGHT_BOTTOM,
        hint,
        egui::FontId::proportional(11.0),
        theme::TEXT_DIM,
    );

    changed
}

/// Draw one symbol: leads, body and reference.
///
/// The geometry comes from [`madarforge_schematic::Symbol`] and the pin connect
/// points from the model, so what is drawn is exactly what ERC and the net
/// resolver see. Nothing here invents coordinates.
fn draw_component(
    painter: &egui::Painter,
    view: &View,
    component: &madarforge_schematic::model::ComponentInstance,
    selected: bool,
) {
    let accent = component
        .spec()
        .map(|spec| theme::accent(spec.accent))
        .unwrap_or(theme::TEXT);

    // ---- leads ------------------------------------------------------------
    // Drawn first so the body covers their inner ends.
    let lead_stroke = Stroke::new(1.4_f32, accent.gamma_multiply(0.85));
    for (_, pin) in component.pins() {
        if let Some(inner) = lead_root(component, pin) {
            painter.line_segment([view.to_screen(inner), view.to_screen(pin)], lead_stroke);
        }
    }

    // ---- body -------------------------------------------------------------
    if let Some((min, max)) = component.body() {
        let body = Rect::from_two_pos(view.to_screen(min), view.to_screen(max));
        let stroke = if selected {
            Stroke::new(2.0_f32, theme::ACCENT)
        } else {
            Stroke::new(1.2_f32, accent)
        };
        painter.rect_filled(body, 3.0, theme::BG_RAISED);
        painter.rect_stroke(body, 3.0, stroke);
    }

    // ---- glyph ------------------------------------------------------------
    // A few parts are recognisable at a glance and not drawing them makes every
    // box look identical; keep these schematic-standard and cheap.
    if let Some(spec) = component.spec() {
        glyph(painter, view, component, spec.id, accent);
    }

    // ---- pins -------------------------------------------------------------
    // Labels sit outside the body on the side the pin leaves from, so they never
    // overlap the glyph. They are only worth drawing once the text fits.
    let body_rect = component.body().map(|(min, max)| {
        Rect::from_two_pos(view.to_screen(min), view.to_screen(max))
    });
    for (name, position) in component.pins() {
        let screen = view.to_screen(position);
        painter.circle_filled(screen, 2.4, accent);
        let Some(body) = body_rect else { continue };
        // A 26-pin MCU at fit zoom would be a wall of text, so only the
        // electrically interesting pins carry a label until you zoom in.
        let crowded = view.scale < 7.0;
        let labelled = !crowded || is_interesting_pin(name);
        if !labelled {
            continue;
        }
        let left = screen.x < body.center().x;
        let above = screen.y < body.center().y;
        let offset = Vec2::new(if left { -5.0 } else { 5.0 }, if above { -5.0 } else { 5.0 });
        let align = match (left, above) {
            (true, true) => egui::Align2::RIGHT_BOTTOM,
            (true, false) => egui::Align2::RIGHT_TOP,
            (false, true) => egui::Align2::LEFT_BOTTOM,
            (false, false) => egui::Align2::LEFT_TOP,
        };
        painter.text(
            screen + offset,
            align,
            name,
            egui::FontId::monospace(9.0),
            theme::TEXT_DIM,
        );
    }

    // ---- reference --------------------------------------------------------
    // Put the reference on the side *away* from the pins: a supply symbol's
    // lead leaves downward, so its name belongs above it, not on top of the
    // "OUT" label. Parts with side pins (the common case) still read below.
    if let Some((min, max)) = component.body() {
        let body = Rect::from_two_pos(view.to_screen(min), view.to_screen(max));
        let pins = component.pins();
        let pin_side = pin_side_of(&pins, component);
        let (pos, align) = match pin_side {
            PinSide::Below => (Pos2::new(body.center().x, body.min.y - 6.0), egui::Align2::CENTER_BOTTOM),
            PinSide::Mixed | PinSide::Side | PinSide::Above | PinSide::None => {
                (Pos2::new(body.center().x, body.max.y + 6.0), egui::Align2::CENTER_TOP)
            }
        };
        painter.text(
            pos,
            align,
            &component.reference,
            egui::FontId::proportional(11.0),
            if selected { theme::ACCENT } else { theme::TEXT },
        );
    }
}

/// Which side of its body a component's pins leave from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PinSide {
    /// Every pin is above the body (a ground symbol).
    Above,
    /// Every pin is below the body (a supply symbol).
    Below,
    /// Pins on the left and right edges (the usual case).
    Side,
    /// Pins escape on more than one axis.
    Mixed,
    /// No pins at all.
    None,
}

/// Classify where a component's pins leave its body.
fn pin_side_of(
    pins: &[(&'static str, Point)],
    component: &madarforge_schematic::model::ComponentInstance,
) -> PinSide {
    let Some((min, max)) = component.body() else {
        return PinSide::None;
    };
    if pins.is_empty() {
        return PinSide::None;
    }
    let above = pins.iter().all(|(_, p)| p.y < min.y);
    let below = pins.iter().all(|(_, p)| p.y > max.y);
    let side = pins
        .iter()
        .all(|(_, p)| p.x < min.x || p.x > max.x);
    match (above, below, side) {
        (true, _, _) => PinSide::Above,
        (_, true, _) => PinSide::Below,
        (_, _, true) => PinSide::Side,
        _ => PinSide::Mixed,
    }
}

/// Pins a reader needs at low zoom: power, ground, and the pins the demo uses.
///
/// Everything else gets a label once the canvas is zoomed in far enough that 26
/// names do not collide.
fn is_interesting_pin(name: &str) -> bool {
    matches!(name.to_ascii_uppercase().as_str(), "VCC" | "GND" | "PB5" | "IN" | "OUT" | "A" | "K" | "1" | "2")
}

/// Where a lead leaves the body: the point on the body edge nearest its pin.
fn lead_root(
    component: &madarforge_schematic::model::ComponentInstance,
    pin: Point,
) -> Option<Point> {
    let (min, max) = component.body()?;
    let x = pin.x.clamp(min.x, max.x);
    let y = pin.y.clamp(min.y, max.y);
    Some(Point::new(x, y))
}

/// Standard schematic marks for the parts where a plain box would be ambiguous.
fn glyph(
    painter: &egui::Painter,
    view: &View,
    component: &madarforge_schematic::model::ComponentInstance,
    type_id: &str,
    accent: Color32,
) {
    let (min, max) = match component.body() {
        Some(b) => b,
        None => return,
    };
    let body = Rect::from_two_pos(view.to_screen(min), view.to_screen(max));
    let stroke = Stroke::new(1.3_f32, accent.gamma_multiply(0.95));
    let centre = body.center();

    match type_id {
        "resistor" => {
            // Zig-zag across the body.
            let w = body.width() * 0.62;
            let h = body.height() * 0.42;
            let mut pts = Vec::new();
            let steps = 6;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let x = centre.x - w * 0.5 + w * t;
                let y = if i == 0 || i == steps {
                    centre.y
                } else if i % 2 == 1 {
                    centre.y - h * 0.5
                } else {
                    centre.y + h * 0.5
                };
                pts.push(Pos2::new(x, y));
            }
            for pair in pts.windows(2) {
                painter.line_segment([pair[0], pair[1]], stroke);
            }
        }
        "capacitor" => {
            // Two parallel plates.
            let gap = body.width() * 0.16;
            let h = body.height() * 0.55;
            for dx in [-gap, gap] {
                painter.line_segment(
                    [
                        Pos2::new(centre.x + dx, centre.y - h * 0.5),
                        Pos2::new(centre.x + dx, centre.y + h * 0.5),
                    ],
                    stroke,
                );
            }
        }
        "led" => {
            // Diode triangle plus cathode bar and two emission arrows.
            let s = body.height() * 0.34;
            let tri = vec![
                Pos2::new(centre.x - s * 0.6, centre.y - s),
                Pos2::new(centre.x - s * 0.6, centre.y + s),
                Pos2::new(centre.x + s * 0.75, centre.y),
            ];
            painter.add(egui::Shape::convex_polygon(tri, Color32::TRANSPARENT, stroke));
            painter.line_segment(
                [
                    Pos2::new(centre.x + s * 0.75, centre.y - s),
                    Pos2::new(centre.x + s * 0.75, centre.y + s),
                ],
                stroke,
            );
            for dy in [-1.0_f32, 0.45] {
                let from = Pos2::new(centre.x + s * 0.2, centre.y + s * dy);
                let to = from + Vec2::new(s * 0.8, -s * 0.7);
                painter.line_segment([from, to], stroke);
                painter.line_segment(
                    [to, to + Vec2::new(-s * 0.3, 0.0)],
                    stroke,
                );
                painter.line_segment(
                    [to, to + Vec2::new(0.0, s * 0.28)],
                    stroke,
                );
            }
        }
        "gnd" => {
            // Three shrinking bars under the lead.
            let top = body.min.y;
            for (i, frac) in [1.0_f32, 0.6, 0.25].iter().enumerate() {
                let w = body.width() * 0.8 * frac;
                let y = top + body.height() * (0.45 + i as f32 * 0.22);
                painter.line_segment(
                    [Pos2::new(centre.x - w * 0.5, y), Pos2::new(centre.x + w * 0.5, y)],
                    stroke,
                );
            }
        }
        "vcc" => {
            // An arrow pointing up, to the rail.
            let tip = Pos2::new(centre.x, body.min.y + body.height() * 0.25);
            painter.line_segment([Pos2::new(centre.x, tip.y), Pos2::new(centre.x, body.max.y - 1.0)], stroke);
            painter.line_segment([tip, tip + Vec2::new(-body.width() * 0.28, body.height() * 0.3)], stroke);
            painter.line_segment([tip, tip + Vec2::new(body.width() * 0.28, body.height() * 0.3)], stroke);
        }
        "button" => {
            // Two contacts and a bar.
            let r = body.width() * 0.22;
            painter.line_segment(
                [Pos2::new(centre.x - r, centre.y - r), Pos2::new(centre.x - r, centre.y + r)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(centre.x + r, centre.y - r), Pos2::new(centre.x + r, centre.y + r)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(centre.x - r * 1.6, centre.y - r * 0.5),
                    Pos2::new(centre.x + r * 1.6, centre.y - r * 0.5),
                ],
                stroke,
            );
        }
        _ => {}
    }
}
