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
pub const GRID_PX: f32 = 10.0;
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
                    let hit = workbench
                        .schematic
                        .components()
                        .find(|c| {
                            let local = view.to_grid(pointer);
                            (local.x - c.position.x).abs() <= 12
                                && (local.y - c.position.y).abs() <= 16
                        })
                        .map(|c| c.id);
                    state.selected = hit;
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

    // ---- components ------------------------------------------------------
    for component in workbench.schematic.components() {
        let selected = state.selected == Some(component.id);
        draw_component(&painter, &view, component, selected);
    }

    // ---- wires -----------------------------------------------------------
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

fn draw_component(
    painter: &egui::Painter,
    view: &View,
    component: &madarforge_schematic::model::ComponentInstance,
    selected: bool,
) {
    let origin = view.to_screen(component.position);
    let accent = component
        .spec()
        .map(|spec| theme::accent(spec.accent))
        .unwrap_or(theme::TEXT);
    let half_w = 12.0 * view.scale;
    let half_h = 16.0 * view.scale;
    let body = Rect::from_center_size(origin, Vec2::new(half_w * 2.0, half_h * 2.0));

    let stroke = if selected {
        Stroke::new(2.0_f32, theme::ACCENT)
    } else {
        Stroke::new(1.2_f32, accent)
    };
    painter.rect_filled(body, 3.0, theme::BG_RAISED);
    painter.rect_stroke(body, 3.0, stroke);

    // Pins, so connectivity is visible rather than implied.
    for (name, position) in component.pins() {
        let screen = view.to_screen(position);
        painter.circle_filled(screen, 2.6, accent);
        if view.scale > 7.0 {
            painter.text(
                screen + Vec2::new(4.0, -4.0),
                egui::Align2::LEFT_BOTTOM,
                name,
                egui::FontId::monospace(9.0),
                theme::TEXT_DIM,
            );
        }
    }

    painter.text(
        origin,
        egui::Align2::CENTER_CENTER,
        &component.reference,
        egui::FontId::proportional(12.0),
        theme::TEXT,
    );
}
