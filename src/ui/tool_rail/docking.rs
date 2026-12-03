use crate::{
    app::App,
    ui::{child, state::ToolRailDock, theme::*},
};
use eframe::egui::*;

#[derive(Clone, Copy)]
struct RailDrag {
    offset: Vec2,
}

fn floating_size(app: &App, workspace: Rect) -> Vec2 {
    let buttons: f32 = if app.editor.current_track().is_instrument() {
        8.0
    } else {
        9.0
    };
    vec2(
        super::WIDTH,
        (buttons * 48.0 + 64.0).min(workspace.height()),
    )
}

fn constrain(origin: Pos2, size: Vec2, workspace: Rect) -> Pos2 {
    pos2(
        origin.x.clamp(
            workspace.left(),
            (workspace.right() - size.x).max(workspace.left()),
        ),
        origin.y.clamp(
            workspace.top(),
            (workspace.bottom() - size.y).max(workspace.top()),
        ),
    )
}

pub fn workspace(app: &mut App, ui: &mut Ui, workspace: Rect) -> Rect {
    let id = Id::new("tool-rail-docking-drag");
    if !ui.input(|input| {
        input.pointer.primary_down() || input.pointer.button_released(PointerButton::Primary)
    }) {
        ui.ctx().data_mut(|data| data.remove::<RailDrag>(id));
    }
    let drag = ui.ctx().data(|data| data.get_temp::<RailDrag>(id));
    let size = floating_size(app, workspace);
    let travel = (workspace.size() - size).max(Vec2::ZERO);
    let saved = workspace.min + travel * Vec2::from(app.view.tool_rail_position);
    let docked = match app.view.tool_rail_dock {
        ToolRailDock::Left => {
            Rect::from_min_size(workspace.min, vec2(super::WIDTH, workspace.height()))
        }
        ToolRailDock::Right => Rect::from_min_max(
            pos2(workspace.right() - super::WIDTH, workspace.top()),
            workspace.max,
        ),
        ToolRailDock::Floating => Rect::from_min_size(saved, size),
    };
    let floating = drag.is_some() || app.view.tool_rail_dock == ToolRailDock::Floating;
    let origin = drag
        .and_then(|drag| {
            ui.input(|input| input.pointer.interact_pos())
                .map(|pointer| pointer - drag.offset)
        })
        .unwrap_or(docked.min);
    let rect = if floating {
        Rect::from_min_size(constrain(origin, size, workspace), size)
    } else {
        docked
    };
    let response = if floating {
        Area::new(Id::new("floating-action-bar"))
            .order(Order::Middle)
            .fixed_pos(rect.min)
            .movable(false)
            .constrain_to(workspace)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                super::show(app, &mut child(ui, rect, "tool-rail"))
            })
            .inner
    } else {
        super::show(app, &mut child(ui, rect, "tool-rail"))
    };
    if response.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        let offset =
            (origin - rect.min).clamp(Vec2::ZERO, (size - Vec2::splat(4.0)).max(Vec2::ZERO));
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, RailDrag { offset }));
    }
    if response.dragged() || response.drag_stopped() {
        let pointer = response.interact_pointer_pos().unwrap_or(rect.center());
        let target = if pointer.x < workspace.left() + super::WIDTH * 1.5 {
            ToolRailDock::Left
        } else if pointer.x > workspace.right() - super::WIDTH * 1.5 {
            ToolRailDock::Right
        } else {
            ToolRailDock::Floating
        };
        let preview = match target {
            ToolRailDock::Left => Some(Rect::from_min_size(
                workspace.min,
                vec2(super::WIDTH, workspace.height()),
            )),
            ToolRailDock::Right => Some(Rect::from_min_max(
                pos2(workspace.right() - super::WIDTH, workspace.top()),
                workspace.max,
            )),
            ToolRailDock::Floating => None,
        };
        if let Some(preview) = preview {
            ui.painter()
                .rect_filled(preview, 3, accent(ui).gamma_multiply(0.20));
            ui.painter()
                .rect_stroke(preview, 3, Stroke::new(1.0, accent(ui)), StrokeKind::Inside);
        }
        if response.drag_stopped() {
            app.view.tool_rail_dock = target;
            for axis in 0..2 {
                app.view.tool_rail_position[axis] = if travel[axis] > 0.0 {
                    ((rect.min[axis] - workspace.min[axis]) / travel[axis]).clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            ui.ctx().data_mut(|data| data.remove::<RailDrag>(id));
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        ui.ctx().request_repaint();
    }
    match app.view.tool_rail_dock {
        ToolRailDock::Left => {
            Rect::from_min_max(workspace.min + vec2(super::WIDTH + 5.0, 0.0), workspace.max)
        }
        ToolRailDock::Right => {
            Rect::from_min_max(workspace.min, workspace.max - vec2(super::WIDTH + 5.0, 0.0))
        }
        ToolRailDock::Floating => workspace,
    }
}
