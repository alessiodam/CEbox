use gpui::{
    AnyElement, Context, Div, DragMoveEvent, EmptyView, SharedString, Stateful, Window, div,
    prelude::*, px, rgb, rgba,
};

use crate::{
    layout::{Area, Layout, Panel, Placement},
    shell::{
        Shell,
        dock::{DROP_HIGHLIGHT, DraggedTab, weighted},
    },
    theme::{COLOR_ACCENT_STRONG, COLOR_BACKGROUND, COLOR_EDGE, COLOR_EDGE_STRONG, COLOR_FAINT},
};

const SPLITTER: f32 = 5.0;
const EDGE_DROP: f32 = 56.0;
const MIN_CENTER: f32 = 240.0;
const MIN_CENTER_HEIGHT: f32 = 120.0;
const CHROME_HEIGHT: f32 = 80.0;

#[derive(Clone, Copy)]
pub enum DraggedSplit {
    Side(Area),
    Pane(Area, usize),
}

fn splitter(id: String, split: DraggedSplit, across: bool) -> Stateful<Div> {
    let line = div().bg(rgb(COLOR_EDGE));
    let handle = div()
        .id(SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(COLOR_BACKGROUND))
        .hover(|style| style.bg(rgb(COLOR_ACCENT_STRONG)))
        .on_drag(split, |_, _, _, cx| cx.new(|_| EmptyView));
    if across {
        handle
            .w_full()
            .h(px(SPLITTER))
            .cursor_row_resize()
            .child(line.w_full().h(px(1.0)))
    } else {
        handle
            .h_full()
            .w(px(SPLITTER))
            .cursor_col_resize()
            .child(line.h_full().w(px(1.0)))
    }
}

fn side_size(area: Area, size: f32, layout: &Layout) -> f32 {
    if layout.panes(area).is_empty() {
        EDGE_DROP
    } else {
        size
    }
}

impl Shell {
    fn drag_side(
        &mut self,
        event: &DragMoveEvent<DraggedSplit>,
        _: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let DraggedSplit::Side(area) = *event.drag(cx) else {
            return;
        };
        let bounds = event.bounds;
        let position = event.event.position;
        let size = match area {
            Area::Left => position.x - bounds.left(),
            Area::Right => bounds.right() - position.x,
            Area::Bottom => bounds.bottom() - position.y,
            Area::Center => return,
        };
        self.layout.set_side(area, f32::from(size));
        cx.notify();
    }

    fn empty_area(&self, area: Area, cx: &mut Context<Shell>) -> Div {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_dashed()
            .border_color(rgb(COLOR_EDGE_STRONG))
            .text_color(rgb(COLOR_FAINT))
            .drag_over::<DraggedTab>(|style, _, _, _| style.bg(rgba(DROP_HIGHLIGHT)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(dragged.0, area, 0, Placement::Tab(None));
                cx.notify();
            }))
            .when(area == Area::Center, |empty| {
                empty.child("Drag a tab here or open one from View")
            })
    }

    fn area(
        &mut self,
        area: Area,
        contents: &mut Vec<(Panel, AnyElement)>,
        cx: &mut Context<Shell>,
    ) -> Option<Div> {
        let panes = self.layout.panes(area).to_vec();
        if panes.is_empty() {
            return (area == Area::Center || cx.has_active_drag())
                .then(|| self.empty_area(area, cx));
        }
        let horizontal = area.is_horizontal();
        let mut container = div()
            .size_full()
            .flex()
            .when(horizontal, |container| container.flex_row())
            .when(!horizontal, |container| container.flex_col())
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedSplit>, _, cx| {
                    let DraggedSplit::Pane(dragged, index) = *event.drag(cx) else {
                        return;
                    };
                    if dragged != area {
                        return;
                    }
                    let bounds = event.bounds;
                    let position = event.event.position;
                    let fraction = if horizontal {
                        f32::from(position.x - bounds.left()) / f32::from(bounds.size.width)
                    } else {
                        f32::from(position.y - bounds.top()) / f32::from(bounds.size.height)
                    };
                    this.layout.resize_split(area, index, fraction);
                    cx.notify();
                }),
            );
        for (index, pane) in panes.iter().enumerate() {
            if index > 0 {
                container = container.child(splitter(
                    format!("split-{}-{index}", area.name()),
                    DraggedSplit::Pane(area, index - 1),
                    !horizontal,
                ));
            }
            container = container
                .child(weighted(pane.weight).child(self.pane(area, index, pane, contents, cx)));
        }
        Some(container)
    }

    pub(super) fn dock_region(
        &mut self,
        contents: Vec<(Panel, AnyElement)>,
        window: &Window,
        cx: &mut Context<Shell>,
    ) -> Stateful<Div> {
        let mut contents = contents;
        let region = div()
            .id("dock-region")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_row()
            .on_drag_move(cx.listener(Shell::drag_side))
            .on_drop(cx.listener(|this, _: &DraggedSplit, _, cx| {
                this.save_layout();
                cx.notify();
            }));
        if let Some((area, index)) = self.layout.maximized_pane() {
            let pane = self.layout.panes(area)[index].clone();
            return region.child(div().flex_1().child(self.pane(
                area,
                index,
                &pane,
                &mut contents,
                cx,
            )));
        }
        let viewport = window.viewport_size();
        let max_side = ((f32::from(viewport.width) - MIN_CENTER) / 2.0).max(EDGE_DROP);
        let max_bottom =
            (f32::from(viewport.height) - CHROME_HEIGHT - MIN_CENTER_HEIGHT).max(EDGE_DROP);
        let left_width = side_size(
            Area::Left,
            self.layout.left_width.min(max_side),
            &self.layout,
        );
        let right_width = side_size(
            Area::Right,
            self.layout.right_width.min(max_side),
            &self.layout,
        );
        let bottom_height = side_size(
            Area::Bottom,
            self.layout.bottom_height.min(max_bottom),
            &self.layout,
        );
        let left_open = !self.layout.panes(Area::Left).is_empty();
        let right_open = !self.layout.panes(Area::Right).is_empty();
        let bottom_open = !self.layout.panes(Area::Bottom).is_empty();
        let left = self.area(Area::Left, &mut contents, cx);
        let center = self.area(Area::Center, &mut contents, cx);
        let bottom = self.area(Area::Bottom, &mut contents, cx);
        let right = self.area(Area::Right, &mut contents, cx);
        let column = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h(px(0.0)).children(center))
            .when_some(bottom, |column, bottom| {
                column
                    .when(bottom_open, |column| {
                        column.child(splitter(
                            "split-bottom".to_string(),
                            DraggedSplit::Side(Area::Bottom),
                            true,
                        ))
                    })
                    .child(div().flex_none().h(px(bottom_height)).child(bottom))
            });
        region
            .when_some(left, |region, left| {
                region
                    .child(div().flex_none().w(px(left_width)).h_full().child(left))
                    .when(left_open, |region| {
                        region.child(splitter(
                            "split-left".to_string(),
                            DraggedSplit::Side(Area::Left),
                            false,
                        ))
                    })
            })
            .child(column)
            .when_some(right, |region, right| {
                region
                    .when(right_open, |region| {
                        region.child(splitter(
                            "split-right".to_string(),
                            DraggedSplit::Side(Area::Right),
                            false,
                        ))
                    })
                    .child(div().flex_none().w(px(right_width)).h_full().child(right))
            })
    }
}
