//! Generic node viewer: everything is derived from the node signatures in
//! the [`Registry`]; only colors come from [`GuiStyle`].

use {
    crate::{
        graph::{GuiNode, GuiSnarl, SnarlGraph, connect, in_pin, layout_inputs, out_pin, prune},
        style::{GuiStyle, contrast_text},
    },
    egui::{
        CollapsingHeader, Color32, CursorIcon, DragValue, Key, Painter, PointerButton, Pos2, Rect,
        Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Style, TextEdit, Ui,
        Vec2, emath::TSTransform, epaint::PathShape, pos2, style::ScrollStyle, vec2,
    },
    egui_commonmark::{CommonMarkCache, CommonMarkViewer},
    egui_snarl::{
        InPin, InPinId, NodeId, OutPin, OutPinId,
        ui::{AnyPins, PinPlacement, PinWireInfo, SnarlPin, SnarlStyle, SnarlViewer},
    },
    corrosint_core::graph::{
        Cardinality, ItemType, NodeEvent, NodeType, ParamDefault, ParamMap, ParamSpec, ParamValue,
        PortType, Registry, TypeChecker, TypeInfo, compatible_input, compatible_output,
    },
    std::{collections::HashMap, ops::RangeInclusive, sync::Arc},
};

const PIN_ROW_HEIGHT: f32 = 16.0;
const BODY_MAX_WIDTH: f32 = 280.0;
const PREVIEW_MAX_HEIGHT: f32 = 160.0;
const MIN_RESULTS_HEIGHT: f32 = 24.0;
const GRIP_SIZE: f32 = 10.0;
const MIN_NODE_SIZE: Vec2 = vec2(80.0, GRIP_SIZE);
const TEXT_MARGIN: Vec2 = vec2(4.0, 2.0);
const MIN_TEXT_WIDTH: f32 = 40.0;
/// Width of text fields fitting their content, unless the content is wider.
const DEFAULT_TEXT_WIDTH: f32 = 160.0;

/// Pin with a small arrow: a circle for single values, a square for lists.
/// Filled when connected.
pub struct CorrosintPin {
    is_input: bool,
    filled: bool,
    many: bool,
    fill: Color32,
    /// Vertical extent of the line joining the pins of the same list input.
    rail: Option<RangeInclusive<f32>>,
}

impl SnarlPin for CorrosintPin {
    fn draw(
        self,
        snarl_style: &SnarlStyle,
        style: &Style,
        rect: Rect,
        painter: &Painter,
    ) -> PinWireInfo {
        const A: Vec2 = vec2(0.64, 0.07);
        const B: Vec2 = vec2(0.64, -0.07);
        const C: Vec2 = vec2(0.72, 0.0);

        let stroke = Stroke::new(1.5, self.fill);
        let (r, g, b, _) = self.fill.to_tuple();
        let translucent = Color32::from_rgba_unmultiplied(r, g, b, 64);

        let size = rect.size();
        let mut pos = rect.min;
        pos.y += 0.5 * size.y;
        pos.x += if self.is_input { 0.3 } else { 0.6 } * size.x;

        painter.add(Shape::Path(PathShape {
            points: vec![pos + A * size, pos + B * size, pos + C * size],
            closed: true,
            fill: translucent,
            stroke: stroke.into(),
        }));

        let radius = 0.5 * size.x;
        if let Some(rail) = self.rail {
            let stroke = Stroke::new(1.5, style.visuals.weak_text_color());
            for (from, to) in [
                (*rail.start(), pos.y - radius),
                (pos.y + radius, *rail.end()),
            ] {
                if from < to {
                    painter.line_segment([pos2(pos.x, from), pos2(pos.x, to)], stroke);
                }
            }
        }
        if self.many {
            let square = Rect::from_center_size(pos, Vec2::splat(2.0 * radius));
            if self.filled {
                painter.rect_filled(square, 2.0, translucent);
            }
            painter.rect_stroke(square, 2.0, stroke, StrokeKind::Middle);
        } else {
            if self.filled {
                painter.add(Shape::circle_filled(pos, radius, translucent));
            }
            painter.add(Shape::circle_stroke(pos, radius, stroke));
        }

        PinWireInfo {
            color: self.fill,
            style: snarl_style.wire_style.unwrap_or_default(),
        }
    }
}

pub struct CorrosintViewer<'a> {
    pub registry: &'a Registry,
    pub style: &'a GuiStyle,
    pub snarl_style: &'a SnarlStyle,
    pub view: &'a mut ViewState,
    /// Nodes the user asked to run during this frame.
    pub run_requests: Vec<NodeId>,
    /// Header fill of each node, to pick a readable text color.
    header_fills: HashMap<NodeId, Color32>,
}

/// Changes of the graph view requested by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewRequest {
    /// 100% zoom, keeping the center of the view fixed.
    ActualSize,
    /// 100% zoom, centered on the graph.
    ActualSizeCentered,
    /// Zoom and center so that the whole graph is visible.
    Fit,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
struct InputRow {
    name: &'static str,
    label: Rect,
    field: Option<Rect>,
}

/// The label of `node` being edited, kept across frames.
struct Rename {
    node: NodeId,
    text: String,
    /// The text field must take the focus (first frame).
    focus: bool,
}

/// Graph view transform, kept across frames so that the displayed one can be
/// snapped to the pixel grid (crisp text) without losing sub-pixel panning.
pub struct ViewState {
    /// Transform shown last frame and the exact one it was rounded from.
    last: Option<(TSTransform, TSTransform)>,
    /// Current zoom factor.
    pub scale: f32,
    pub pixels_per_point: f32,
    /// Screen area of the graph view.
    pub viewport: Rect,
    /// Applied as soon as the node sizes are known.
    pub request: Option<ViewRequest>,
    /// Node rects of the last frame, in graph coordinates.
    node_rects: HashMap<NodeId, Rect>,
    /// Label being edited in a node header.
    rename: Option<Rename>,
    /// Resize grips drawn last frame, in graph coordinates.
    #[cfg(test)]
    grips: HashMap<NodeId, Rect>,
    /// Node titles drawn last frame, in graph coordinates.
    #[cfg(test)]
    titles: HashMap<NodeId, Rect>,
    /// Inline input editors drawn last frame, in graph coordinates.
    #[cfg(test)]
    fields: HashMap<NodeId, Vec<InputRow>>,
    /// Shared cache for node description markdown.
    markdown_cache: CommonMarkCache,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            last: None,
            scale: 1.0,
            pixels_per_point: 1.0,
            viewport: Rect::NOTHING,
            request: None,
            node_rects: HashMap::new(),
            rename: None,
            #[cfg(test)]
            grips: HashMap::new(),
            #[cfg(test)]
            titles: HashMap::new(),
            #[cfg(test)]
            fields: HashMap::new(),
            markdown_cache: CommonMarkCache::default(),
        }
    }
}

impl ViewState {
    /// Margin around the graph when fitting it to the view, in points.
    const FIT_MARGIN: f32 = 40.0;

    /// `zoom_range` bounds the zoom of [`ViewRequest::Fit`]; `has_nodes` tells
    /// whether requests must wait for the node sizes.
    fn apply(
        &mut self,
        to_global: &mut TSTransform,
        has_nodes: bool,
        zoom_range: RangeInclusive<f32>,
    ) {
        let mut exact = *to_global;
        if let Some((shown, last_exact)) = self.last
            && exact.scaling == shown.scaling
        {
            exact.translation = last_exact.translation + (exact.translation - shown.translation);
        }

        // Rects are recorded again while the nodes are drawn this frame.
        let rects = std::mem::take(&mut self.node_rects);
        let graph = rects
            .values()
            .fold(Rect::NOTHING, |all, rect| all.union(*rect));
        if let Some(request) = self.request
            && self.viewport.is_positive()
            && (graph.is_positive() || !has_nodes)
        {
            self.request = None;
            let view_center = self.viewport.center();
            let graph_center = if graph.is_positive() {
                graph.center()
            } else {
                exact.inverse() * view_center
            };
            let (scaling, target) = match request {
                ViewRequest::ActualSize => (1.0, exact.inverse() * view_center),
                ViewRequest::ActualSizeCentered => (1.0, graph_center),
                ViewRequest::Fit if graph.is_positive() => {
                    let graph = graph.expand(Self::FIT_MARGIN);
                    let scaling = (self.viewport.width() / graph.width())
                        .min(self.viewport.height() / graph.height())
                        .clamp(*zoom_range.start(), *zoom_range.end());
                    (scaling, graph_center)
                }
                ViewRequest::Fit => (1.0, graph_center),
            };
            exact.scaling = scaling;
            exact.translation = view_center.to_vec2() - target.to_vec2() * scaling;
        }

        // At 100% zoom, a pixel-aligned translation renders text natively.
        let ppp = self.pixels_per_point.max(f32::EPSILON);
        let mut shown = exact;
        shown.translation = (exact.translation * ppp).round() / ppp;

        *to_global = shown;
        self.last = Some((shown, exact));
        self.scale = exact.scaling;
    }
}
impl<'a> CorrosintViewer<'a> {
    pub fn new(
        registry: &'a Registry,
        style: &'a GuiStyle,
        snarl_style: &'a SnarlStyle,
        view: &'a mut ViewState,
    ) -> Self {
        Self {
            registry,
            style,
            snarl_style,
            view,
            run_requests: Vec::new(),
            header_fills: HashMap::new(),
        }
    }

    fn tooltip_markdown(node_type: &NodeType) -> String {
        let info = node_type.info();
        let mut markdown = String::new();

        if !info.description.is_empty() {
            markdown.push_str(info.description);
        }
        if !node_type.inputs().is_empty() {
            if !markdown.is_empty() {
                markdown.push_str("\n\n");
            }
            markdown.push_str("### Inputs");
            for port in node_type.inputs() {
                markdown.push_str(&format!("\n- `{}` — `{}`", port.name, port.ty));
            }
        }
        if !node_type.outputs().is_empty() {
            if !markdown.is_empty() {
                markdown.push_str("\n\n");
            }
            markdown.push_str("### Outputs");
            for port in node_type.outputs() {
                markdown.push_str(&format!("\n- `{}` — `{}`", port.name, port.ty));
            }
        }

        markdown
    }

    /// Horizontal space the output pin shape takes inside the node.
    fn output_pin_clearance(&self, ui: &Ui) -> f32 {
        let pin_size = self
            .snarl_style
            .pin_size
            .unwrap_or(ui.spacing().interact_size.y * 0.6);
        match self.snarl_style.pin_placement.unwrap_or_default() {
            PinPlacement::Inside => pin_size,
            PinPlacement::Edge => pin_size * 0.5,
            PinPlacement::Outside { .. } => 0.0,
        }
    }

    fn node_type(&self, node: &GuiNode) -> Option<&'a Arc<NodeType>> {
        self.registry.get(&node.instance.kind)
    }

    fn start_rename(&mut self, node: NodeId, snarl: &GuiSnarl) {
        self.view.rename = Some(Rename {
            node,
            text: snarl[node].instance.label.clone().unwrap_or_default(),
            focus: true,
        });
    }

    /// Text field editing the label of `node`: Enter or clicking elsewhere
    /// applies it, Escape cancels, and an empty label shows the title again.
    fn rename_ui(&mut self, ui: &mut Ui, node: NodeId, snarl: &mut GuiSnarl) {
        let hint = match self.node_type(&snarl[node]) {
            Some(node_type) => node_type.info().title,
            None => snarl[node].instance.kind.as_str(),
        };
        let Some(rename) = &mut self.view.rename else {
            return;
        };
        let response = ui
            .scope(|ui| {
                // The header text color is meant for the header, not for the field.
                ui.visuals_mut().override_text_color = None;
                ui.add(
                    TextEdit::singleline(&mut rename.text)
                        .hint_text(hint)
                        .margin(TEXT_MARGIN)
                        .desired_width(DEFAULT_TEXT_WIDTH),
                )
            })
            .inner;
        if rename.focus {
            response.request_focus();
            rename.focus = false;
        } else if response.lost_focus() {
            if !ui.input(|input| input.key_pressed(Key::Escape)) {
                let text = std::mem::take(&mut rename.text);
                snarl[node].instance.set_label(&text);
            }
            self.view.rename = None;
        }
    }

    fn pin(
        &self,
        is_input: bool,
        connected: bool,
        port: Option<PortType>,
        color: Color32,
    ) -> CorrosintPin {
        CorrosintPin {
            is_input,
            filled: connected,
            many: port.is_some_and(|p| p.cardinality == Cardinality::Many),
            fill: color,
            rail: None,
        }
    }

    fn color_of(&self, ty: Option<&'static TypeInfo>, item: ItemType) -> Color32 {
        match ty {
            Some(ty) => self.style.type_color(ty.name()),
            None => self.style.item_color(item),
        }
    }

    fn show_status(&self, ui: &mut Ui, node: NodeId, status: &NodeEvent, height: Option<f32>) {
        match status {
            NodeEvent::Started => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.colored_label(self.style.running_color, "Running…");
                });
            }
            NodeEvent::Failed(error) => {
                results_area(ui, node, height, |ui| {
                    ui.colored_label(self.style.error_color, error);
                });
            }
            NodeEvent::Finished { outputs, reports }
                if outputs.is_empty() && reports.is_empty() =>
            {
                ui.colored_label(self.style.success_color, "Done");
            }
            NodeEvent::Finished { outputs, reports } => {
                results_area(ui, node, height, |ui| {
                    for (index, output) in outputs.iter().enumerate() {
                        CollapsingHeader::new(format!("{}: {} item(s)", output.name, output.count))
                            .id_salt((node, "output", index))
                            .default_open(true)
                            .show(ui, |ui| {
                                for item in &output.items {
                                    ui.label(item);
                                }
                                let hidden = output.count - output.items.len();
                                if hidden > 0 {
                                    ui.weak(format!("… {hidden} more"));
                                }
                            });
                    }
                    if !reports.is_empty() {
                        CollapsingHeader::new("Report")
                            .id_salt((node, "report"))
                            .show(ui, |ui| {
                                for report in reports {
                                    ui.monospace(report);
                                }
                            });
                    }
                });
            }
        }
    }
}

/// Framed, scrollable area with a scrollbar that is always visible when the
/// content overflows. `height` is the total height to fill, `None` to fit the
/// content up to [`PREVIEW_MAX_HEIGHT`].
fn results_area(
    ui: &mut Ui,
    node: NodeId,
    height: Option<f32>,
    add_contents: impl FnOnce(&mut Ui),
) {
    const MARGIN: f32 = 4.0;
    let visuals = ui.visuals();
    let frame = egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(4.0)
        .inner_margin(MARGIN);

    frame.show(ui, |ui| {
        ui.spacing_mut().scroll = ScrollStyle {
            bar_width: 8.0,
            dormant_background_opacity: 0.6,
            dormant_handle_opacity: 0.8,
            active_background_opacity: 0.7,
            active_handle_opacity: 0.9,
            ..ScrollStyle::solid()
        };
        let area = ScrollArea::vertical().id_salt((node, "results"));
        let area = match height {
            Some(height) => {
                let inner = (height - 2.0 * MARGIN - 2.0).max(MIN_RESULTS_HEIGHT);
                area.max_height(inner).auto_shrink(false)
            }
            None => area
                .max_height(PREVIEW_MAX_HEIGHT)
                .auto_shrink([false, true]),
        };
        area.show(ui, add_contents);
    });
}

/// Draws the diagonal lines of a resize grip in the bottom-right corner of `rect`.
fn paint_grip(ui: &Ui, rect: Rect, response: &Response) {
    let stroke = ui.style().interact(response).fg_stroke;
    let painter = ui.painter();
    let corner = rect.right_bottom();
    for step in 1..=3 {
        let offset = rect.width() * step as f32 / 3.0;
        painter.line_segment(
            [corner - vec2(offset, 0.0), corner - vec2(0.0, offset)],
            stroke,
        );
    }
}

fn input_editor_spec(
    name: &'static str,
    port: PortType,
    binding: Option<&'static TypeInfo>,
) -> Option<ParamSpec> {
    Some(match ParamDefault::for_port(port, binding)? {
        ParamDefault::Text(_) => ParamSpec::text(name, ""),
        ParamDefault::Number(_) => ParamSpec::number(name, 0.0),
        ParamDefault::Integer(_) => ParamSpec::integer(name, 0),
        ParamDefault::Bool(_) => ParamSpec::bool(name, false),
    })
}

/// Text fields fit their content, up to the available space.
fn param_editor(ui: &mut Ui, spec: &ParamSpec, params: &mut ParamMap, resized: bool) -> Response {
    let default = spec.default.to_value();
    let value = params
        .entry(spec.name.to_owned())
        .or_insert_with(|| default.clone());
    if !spec.allows(value) {
        *value = default;
    }
    match value {
        ParamValue::Text(text) if !spec.choices.is_empty() => {
            let mut changed = false;
            let mut response = egui::ComboBox::from_id_salt(spec.name)
                .selected_text(text.as_str())
                .show_ui(ui, |ui| {
                    for &choice in spec.choices {
                        changed |= ui
                            .selectable_value(text, choice.to_owned(), choice)
                            .changed();
                    }
                })
                .response;
            if changed {
                response.mark_changed();
            }
            response
        }
        ParamValue::Text(text) => {
            let margin = TEXT_MARGIN.x * 2.0;
            let shown = if spec.secret { "" } else { text.as_str() };
            // Room for the cursor at the end of the text.
            let content = 8.0
                + egui::WidgetText::from(shown)
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Body,
                    )
                    .size()
                    .x;
            let available = if resized {
                ui.available_width() - margin
            } else {
                BODY_MAX_WIDTH - (ui.next_widget_position().x - ui.min_rect().left()) - margin
            }
            .max(MIN_TEXT_WIDTH);
            let width = content.clamp(DEFAULT_TEXT_WIDTH.min(available), available);
            if !resized {
                ui.set_min_width(width + margin);
            }
            let truncated = (content > width).then(|| text.clone());
            let response = ui.add(
                TextEdit::singleline(text)
                    .password(spec.secret)
                    .margin(TEXT_MARGIN)
                    .desired_width(width),
            );
            match truncated {
                Some(text) => response.on_hover_text(text),
                None => response,
            }
        }
        ParamValue::Number(number) => ui.add(DragValue::new(number).speed(0.1)),
        ParamValue::Integer(integer) => ui.add(DragValue::new(integer).speed(0.2)),
        ParamValue::Bool(flag) => ui.checkbox(flag, ""),
    }
}

impl SnarlViewer<GuiNode> for CorrosintViewer<'_> {
    fn current_transform(&mut self, to_global: &mut TSTransform, snarl: &mut GuiSnarl) {
        #[cfg(test)]
        self.view.fields.clear();
        let min_scale = self.snarl_style.min_scale.unwrap_or(0.2);
        let max_scale = self.snarl_style.max_scale.unwrap_or(2.0).max(min_scale);
        let has_nodes = snarl.nodes().next().is_some();
        self.view.apply(to_global, has_nodes, min_scale..=max_scale);
        // Called before the nodes are drawn. egui-snarl removes the wires
        // dragged away from an input with Ctrl itself, leaving empty pins.
        layout_inputs(self.registry, snarl);
    }

    fn final_node_rect(&mut self, node: NodeId, rect: Rect, _ui: &mut Ui, _snarl: &mut GuiSnarl) {
        self.view.node_rects.insert(node, rect);
    }

    fn title(&mut self, node: &GuiNode) -> String {
        match (&node.instance.label, self.node_type(node)) {
            (Some(label), _) => label.clone(),
            (None, Some(node_type)) => node_type.info().title.to_owned(),
            (None, None) => format!("Unknown ({})", node.instance.kind),
        }
    }

    fn header_frame(
        &mut self,
        default: egui::Frame,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        snarl: &GuiSnarl,
    ) -> egui::Frame {
        let color = match self.node_type(&snarl[node]) {
            Some(node_type) => self.style.category_color(node_type.info().category),
            None => self.style.unknown_color,
        };
        let fill = self.style.header_fill(default.fill, color);
        self.header_fills.insert(node, fill);
        default.fill(fill)
    }

    fn show_header(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) {
        let title = self.title(&snarl[node]);
        let known = self.node_type(&snarl[node]).is_some();
        let text_color = self.header_fills.get(&node).copied().map(contrast_text);
        if text_color.is_some() {
            ui.visuals_mut().override_text_color = text_color;
        }
        let renaming = self.view.rename.as_ref().is_some_and(|r| r.node == node);
        ui.horizontal(|ui| {
            if renaming {
                self.rename_ui(ui, node, snarl);
            } else {
                let mut title = RichText::new(title).strong();
                if let Some(color) = text_color {
                    title = title.color(color);
                }
                // Not selectable, so that the title drags the node.
                let response = ui.add(egui::Label::new(title).selectable(false));
                let double_clicked =
                    ui.input(|input| input.pointer.button_double_clicked(PointerButton::Primary));
                // While clicking, only the node frame counts as hovered.
                if response.contains_pointer() && double_clicked {
                    self.start_rename(node, snarl);
                }
                #[cfg(test)]
                self.view.titles.insert(node, response.rect);
            }
            match &snarl[node].status {
                Some(NodeEvent::Started) => {
                    ui.spinner();
                }
                Some(NodeEvent::Finished { .. }) => {
                    ui.colored_label(self.style.success_color, "✔");
                }
                Some(NodeEvent::Failed(error)) => {
                    ui.colored_label(self.style.error_color, "✖")
                        .on_hover_text(error);
                }
                None => {}
            }
            if known
                && ui
                    .add(egui::Button::new("▶").frame(false).small())
                    .on_hover_text("Run this node and everything it depends on")
                    .clicked()
            {
                self.run_requests.push(node);
            }
        });
    }

    fn inputs(&mut self, node: &GuiNode) -> usize {
        match self.node_type(node) {
            Some(_) => node.input_count(),
            None => 0,
        }
    }

    fn outputs(&mut self, node: &GuiNode) -> usize {
        self.node_type(node).map_or(0, |t| t.outputs().len())
    }

    fn show_input(
        &mut self,
        pin: &InPin,
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) -> impl SnarlPin + 'static {
        let node_type = self.node_type(&snarl[pin.id.node]);
        let graph = SnarlGraph(snarl);
        let checker = TypeChecker::new(self.registry, &graph);
        let connected = !pin.remotes.is_empty();
        let slot = snarl[pin.id.node].input_slot(pin.id.input);
        let Some((slot, node_type, port)) = slot.and_then(|slot| {
            let node_type = node_type?;
            Some((slot, node_type, node_type.inputs().get(slot.port)?))
        }) else {
            return self.pin(true, connected, None, self.style.unknown_color);
        };

        // Each wire of a `Many` input has its own pin, colored by its source.
        let ty = pin
            .remotes
            .iter()
            .find_map(|&source| checker.output_type(out_pin(source))?.ty)
            .or_else(|| match port.ty.item {
                ItemType::Generic => checker.generic_binding(pin.id.node),
                _ => None,
            });
        let color = self.color_of(ty, port.ty.item);
        let port_connected = connected
            || snarl.wires().any(|(_, to)| {
                to.node == pin.id.node
                    && snarl[pin.id.node]
                        .input_slot(to.input)
                        .is_some_and(|connected_slot| connected_slot.port == slot.port)
            });
        let input_spec = node_type
            .input_param(slot.port)
            .is_none()
            .then(|| input_editor_spec(port.name, port.ty, checker.generic_binding(pin.id.node)))
            .flatten();

        // The pin is centered on the row given by egui-snarl, before resizing it.
        let row = ui.max_rect();
        let gap = ui.spacing().item_spacing.y;
        let rail = (slot.count > 1).then(|| {
            let top = if slot.index > 0 {
                row.top() - gap
            } else {
                row.center().y
            };
            let last = slot.index + 1 == slot.count;
            let bottom = if last {
                row.center().y
            } else {
                row.bottom() + gap
            };
            top..=bottom
        });

        ui.set_height(PIN_ROW_HEIGHT);
        if let Some(spec) = node_type.input_param(slot.port) {
            let _label = ui.label(spec.name).on_hover_text(port.ty.to_string());
            let _field = if port_connected {
                None
            } else {
                let size = snarl[pin.id.node].size.map(|size| size[0]);
                Some(
                    param_editor(
                        ui,
                        spec,
                        &mut snarl[pin.id.node].instance.params,
                        size.is_some(),
                    )
                    .rect,
                )
            };
            #[cfg(test)]
            self.view
                .fields
                .entry(pin.id.node)
                .or_default()
                .push(InputRow {
                    name: spec.name,
                    label: _label.rect,
                    field: _field,
                });
        } else if slot.index == 0 {
            let _label = ui.label(port.name).on_hover_text(port.ty.to_string());
            let _field = if port_connected {
                None
            } else {
                input_spec.map(|spec| {
                    let size = snarl[pin.id.node].size.map(|size| size[0]);
                    let has_value = snarl[pin.id.node]
                        .instance
                        .input_values
                        .contains_key(port.name);
                    let response = param_editor(
                        ui,
                        &spec,
                        &mut snarl[pin.id.node].instance.input_values,
                        size.is_some(),
                    );
                    if port.ty.cardinality == Cardinality::Optional
                        && !has_value
                        && !response.changed()
                    {
                        snarl[pin.id.node].instance.input_values.remove(port.name);
                    }
                    response.rect
                })
            };
            #[cfg(test)]
            self.view
                .fields
                .entry(pin.id.node)
                .or_default()
                .push(InputRow {
                    name: port.name,
                    label: _label.rect,
                    field: _field,
                });
        } else if !connected {
            ui.weak("+")
                .on_hover_text(format!("Connect here to add to `{}`", port.name));
        }
        CorrosintPin {
            rail,
            ..self.pin(true, connected, Some(port.ty), color)
        }
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) -> impl SnarlPin + 'static {
        let graph = SnarlGraph(snarl);
        let checker = TypeChecker::new(self.registry, &graph);
        let connected = !pin.remotes.is_empty();
        let Some(port) = checker
            .node_type(pin.id.node)
            .and_then(|t| t.outputs().get(pin.id.output))
        else {
            return self.pin(false, connected, None, self.style.unknown_color);
        };

        let ty = checker.output_type(out_pin(pin.id)).and_then(|t| t.ty);
        let color = self.color_of(ty, port.ty.item);
        let type_name = match ty {
            Some(ty) => PortType {
                item: ItemType::Concrete(ty),
                ..port.ty
            }
            .to_string(),
            None => port.ty.to_string(),
        };

        // The pin row is right-to-left. egui-snarl 0.12 reserves the pin's
        // space on the wrong side for outputs, so reserve it here.
        ui.set_height(PIN_ROW_HEIGHT);
        ui.add_space(self.output_pin_clearance(ui));
        ui.label(port.name).on_hover_text(type_name);
        self.pin(false, connected, Some(port.ty), color)
    }

    /// Everything below the pins goes in the footer, which spans the whole
    /// node width. (egui-snarl 0.12 misplaces the footer when a node also has a body.)
    fn has_body(&mut self, _node: &GuiNode) -> bool {
        false
    }

    fn has_footer(&mut self, _node: &GuiNode) -> bool {
        true
    }

    /// Run results and a grip that resizes the node
    /// (double-click: fit the content).
    fn show_footer(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) {
        let footer = ui.max_rect();
        let node_type = self.node_type(&snarl[node]);
        let gui_node = &mut snarl[node];
        let size = gui_node.size.map(Vec2::from);

        let content = ui
            .vertical(|ui| {
                match size {
                    Some(size) => ui.set_width(size.x),
                    None => ui.set_max_width(BODY_MAX_WIDTH),
                }
                let top = ui.cursor().top();

                if node_type.is_none() {
                    ui.colored_label(
                        self.style.unknown_color,
                        "This node type no longer exists.\nRemove it from the graph.",
                    );
                }

                if let Some(status) = &gui_node.status {
                    // The results box is followed by item spacing, then the grip row.
                    let spacing = ui.spacing().item_spacing.y;
                    let height =
                        size.map(|size| top + size.y - GRIP_SIZE - spacing - ui.cursor().top());
                    self.show_status(ui, node, status, height);
                }
                match size {
                    Some(size) => ui.add_space((top + size.y - ui.cursor().top()).max(0.0)),
                    None => ui.add_space(GRIP_SIZE),
                }
                ui.min_rect()
            })
            .inner;

        let right = footer.right().max(content.right());
        let grip = Rect::from_min_max(
            pos2(right - GRIP_SIZE, content.bottom() - GRIP_SIZE),
            pos2(right, content.bottom()),
        );
        let response = ui
            .interact(
                grip,
                ui.id().with((node, "resize")),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeNwSe)
            .on_hover_text("Drag to resize, double-click to fit the content");
        paint_grip(ui, grip, &response);
        #[cfg(test)]
        {
            self.view.grips.insert(node, grip);
        }

        if response.double_clicked() {
            gui_node.size = None;
        } else if response.dragged() {
            // Size at drag start plus the total pointer movement, so the grip
            // stays under the cursor even when the content imposes a minimum size.
            let drag_id = response.id.with("drag");
            let shown = vec2(right - footer.left(), content.height());
            let (start, mut moved) = if response.drag_started() {
                (shown, Vec2::ZERO)
            } else {
                ui.data(|d| d.get_temp::<(Vec2, Vec2)>(drag_id))
                    .unwrap_or((shown, Vec2::ZERO))
            };
            moved += response.drag_delta();
            ui.data_mut(|d| d.insert_temp(drag_id, (start, moved)));
            gui_node.size = Some((start + moved).max(MIN_NODE_SIZE).into());
        }
    }

    fn has_on_hover_popup(&mut self, node: &GuiNode) -> bool {
        self.node_type(node).is_some()
    }

    fn show_on_hover_popup(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) {
        let Some(node_type) = self.node_type(&snarl[node]) else {
            return;
        };
        let info = node_type.info();
        ui.strong(info.title);
        let markdown = Self::tooltip_markdown(node_type);
        if !markdown.is_empty() {
            CommonMarkViewer::new().show(ui, &mut self.view.markdown_cache, &markdown);
        }
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut GuiSnarl) {
        connect(self.registry, snarl, from.id, to.id);
    }

    fn disconnect(&mut self, from: &OutPin, to: &InPin, snarl: &mut GuiSnarl) {
        snarl.disconnect(from.id, to.id);
        prune(self.registry, snarl);
    }

    fn drop_outputs(&mut self, pin: &OutPin, snarl: &mut GuiSnarl) {
        snarl.drop_outputs(pin.id);
        prune(self.registry, snarl);
    }

    fn drop_inputs(&mut self, pin: &InPin, snarl: &mut GuiSnarl) {
        snarl.drop_inputs(pin.id);
        prune(self.registry, snarl);
    }

    fn has_graph_menu(&mut self, _pos: Pos2, _snarl: &mut GuiSnarl) -> bool {
        true
    }

    fn show_graph_menu(&mut self, pos: Pos2, ui: &mut Ui, snarl: &mut GuiSnarl) {
        let registry = self.registry;
        ui.label("Add node");
        for category in registry.categories() {
            ui.menu_button(category, |ui| {
                for node_type in registry.iter().filter(|t| t.info().category == category) {
                    let info = node_type.info();
                    if ui
                        .button(info.title)
                        .on_hover_ui(|ui| {
                            let markdown = Self::tooltip_markdown(node_type);
                            if !markdown.is_empty() {
                                CommonMarkViewer::new().show(
                                    ui,
                                    &mut self.view.markdown_cache,
                                    &markdown,
                                );
                            }
                        })
                        .clicked()
                    {
                        snarl.insert_node(pos, GuiNode::new(node_type));
                        ui.close();
                    }
                }
            });
        }
    }

    fn has_dropped_wire_menu(&mut self, _src_pins: AnyPins, _snarl: &mut GuiSnarl) -> bool {
        true
    }

    fn show_dropped_wire_menu(
        &mut self,
        pos: Pos2,
        ui: &mut Ui,
        src_pins: AnyPins,
        snarl: &mut GuiSnarl,
    ) {
        let registry = self.registry;
        ui.label("Add node");

        match src_pins {
            AnyPins::Out(pins) => {
                let Some(&source) = pins.first() else {
                    return;
                };
                let Some(output) =
                    TypeChecker::new(registry, &SnarlGraph(snarl)).output_type(out_pin(source))
                else {
                    return;
                };
                for node_type in registry.iter() {
                    let Some(input) = compatible_input(node_type, output) else {
                        continue;
                    };
                    if ui.button(node_type.info().title).clicked() {
                        let new_node = GuiNode::new(node_type);
                        let input = new_node.input_pin(input);
                        let node = snarl.insert_node(pos, new_node);
                        if let Some(input) = input {
                            connect(registry, snarl, source, InPinId { node, input });
                        }
                        ui.close();
                    }
                }
            }
            AnyPins::In(pins) => {
                let targets: Vec<_> = {
                    let graph = SnarlGraph(snarl);
                    let checker = TypeChecker::new(registry, &graph);
                    pins.iter()
                        .filter_map(|&pin| {
                            let port = checker.input_port(in_pin(snarl, pin)?)?;
                            Some((pin, port, checker.generic_binding(pin.node)))
                        })
                        .collect()
                };
                for node_type in registry.iter() {
                    let matches: Vec<_> = targets
                        .iter()
                        .filter_map(|&(pin, port, binding)| {
                            compatible_output(node_type, port, binding).map(|output| (pin, output))
                        })
                        .collect();
                    if matches.is_empty() {
                        continue;
                    }
                    if ui.button(node_type.info().title).clicked() {
                        let node = snarl.insert_node(pos, GuiNode::new(node_type));
                        for (pin, output) in matches {
                            connect(registry, snarl, OutPinId { node, output }, pin);
                        }
                        ui.close();
                    }
                }
            }
        }
    }

    fn has_node_menu(&mut self, _node: &GuiNode) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _inputs: &[InPin],
        _outputs: &[OutPin],
        ui: &mut Ui,
        snarl: &mut GuiSnarl,
    ) {
        if self.node_type(&snarl[node]).is_some() && ui.button("Run").clicked() {
            self.run_requests.push(node);
            ui.close();
        }
        if ui.button("Rename…").clicked() {
            self.start_rename(node, snarl);
            ui.close();
        }
        if ui.button("Remove").clicked() {
            snarl.remove_node(node);
            prune(self.registry, snarl);
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::graph::{GuiNode, bundled_registry},
        egui::{Event, Id, Modifiers, PointerButton, RawInput},
        egui_snarl::Snarl,
    };

    #[test]
    fn view_is_pixel_aligned_without_losing_slow_pans() {
        let mut view = ViewState {
            pixels_per_point: 1.25,
            ..Default::default()
        };
        let mut to_global = TSTransform::new(vec2(10.0, 0.0), 1.0);
        view.apply(&mut to_global, false, ZOOM);
        assert_eq!(to_global.translation.x * 1.25, (10.0_f32 * 1.25).round());

        // Pans smaller than a pixel per frame must still add up.
        let start = to_global.translation.x;
        for _ in 0..10 {
            to_global.translation.x += 0.2;
            view.apply(&mut to_global, false, ZOOM);
        }
        assert!((to_global.translation.x - start - 2.0).abs() <= 0.5 / 1.25);
    }

    const ZOOM: RangeInclusive<f32> = 0.2..=2.0;

    fn view_with_graph(graph: &[Rect]) -> ViewState {
        let mut view = ViewState {
            viewport: Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0)),
            ..Default::default()
        };
        for (index, rect) in graph.iter().enumerate() {
            view.node_rects.insert(NodeId(index), *rect);
        }
        view
    }

    #[test]
    fn actual_size_keeps_the_view_center_fixed() {
        let mut view = view_with_graph(&[]);
        let mut to_global = TSTransform::new(vec2(40.0, 20.0), 0.5);
        let center = view.viewport.center();
        let graph_point = to_global.inverse() * center;

        view.request = Some(ViewRequest::ActualSize);
        view.apply(&mut to_global, false, ZOOM);

        assert_eq!(to_global.scaling, 1.0);
        assert_eq!(view.scale, 1.0);
        assert!((to_global * graph_point - center).length() < 1.0);
        assert_eq!(view.request, None);
    }

    #[test]
    fn actual_size_centered_waits_for_the_node_sizes() {
        let graph = Rect::from_min_max(pos2(1000.0, 1000.0), pos2(1400.0, 1200.0));
        let mut view = view_with_graph(&[]);
        let mut to_global = TSTransform::new(Vec2::ZERO, 0.4);
        view.request = Some(ViewRequest::ActualSizeCentered);

        view.apply(&mut to_global, true, ZOOM);
        assert_eq!(
            view.request,
            Some(ViewRequest::ActualSizeCentered),
            "no node sizes yet"
        );

        view.node_rects.insert(NodeId(0), graph);
        view.apply(&mut to_global, true, ZOOM);
        assert_eq!(to_global.scaling, 1.0);
        assert!((to_global * graph.center() - view.viewport.center()).length() < 1.0);
    }

    #[test]
    fn fit_shows_the_whole_graph_within_the_zoom_limits() {
        let wide = [
            Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0)),
            Rect::from_min_size(pos2(2800.0, 400.0), vec2(200.0, 100.0)),
        ];
        let mut view = view_with_graph(&wide);
        let mut to_global = TSTransform::default();
        view.request = Some(ViewRequest::Fit);
        view.apply(&mut to_global, true, ZOOM);

        let expected = 800.0 / (3000.0 + 2.0 * ViewState::FIT_MARGIN);
        assert!((to_global.scaling - expected).abs() < 1e-4);
        for rect in wide {
            assert!(view.viewport.contains_rect(to_global * rect));
        }

        // A tiny graph is not zoomed in beyond the maximum.
        let mut view = view_with_graph(&[Rect::from_min_size(Pos2::ZERO, vec2(50.0, 20.0))]);
        view.request = Some(ViewRequest::Fit);
        view.apply(&mut to_global, true, ZOOM);
        assert_eq!(to_global.scaling, 2.0);
    }
    struct Harness {
        ctx: egui::Context,
        registry: Arc<Registry>,
        style: GuiStyle,
        snarl_style: SnarlStyle,
        view: ViewState,
        snarl: GuiSnarl,
        time: f64,
        ppp: f32,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                registry: bundled_registry(),
                style: GuiStyle::default(),
                snarl_style: SnarlStyle::new(),
                view: ViewState::default(),
                snarl: Snarl::new(),
                time: 0.0,
                ppp: 1.0,
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(self.ppp);
            let Self {
                ctx,
                registry,
                style,
                snarl_style,
                view,
                snarl,
                ..
            } = self;
            let mut output = ctx.run_ui(input, |ui| {
                let mut viewer = CorrosintViewer::new(registry, style, snarl_style, view);
                snarl.show(&mut viewer, snarl_style, Id::new("snarl"), ui);
            });
            output.textures_delta.clear();
        }

        fn grip_on_screen(&self, node: NodeId) -> Pos2 {
            let (shown, _) = self.view.last.expect("a frame was shown");
            shown * self.view.grips[&node].center()
        }

        fn title_on_screen(&self, node: NodeId) -> Pos2 {
            let (shown, _) = self.view.last.expect("a frame was shown");
            shown * self.view.titles[&node].center()
        }

        fn field(&self, node: NodeId, name: &str) -> Rect {
            self.view.fields[&node]
                .iter()
                .find(|row| row.name == name)
                .and_then(|row| row.field)
                .unwrap_or_else(|| panic!("no editor for `{name}` on {node:?}"))
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn double_click(&mut self, pos: Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for _ in 0..2 {
                self.press(pos, true);
                self.press(pos, false);
            }
        }

        fn press(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    #[test]
    fn dragging_the_grip_resizes_the_node_and_double_click_resets_it() {
        let mut h = Harness::new();
        let mut node = GuiNode::new(h.registry.get("select").unwrap());
        node.size = Some([200.0, 120.0]);
        let id = h.snarl.insert_node(pos2(100.0, 100.0), node);
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let node_pos = h.snarl.get_node_info(id).unwrap().pos;

        let start = h.grip_on_screen(id);
        h.frame(vec![Event::PointerMoved(start)]);
        h.press(start, true);
        let screen_delta = vec2(60.0, 40.0);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(
                start + screen_delta * step as f32 / 10.0,
            )]);
        }
        h.press(start + screen_delta, false);

        let [width, height] = h.snarl[id].size.unwrap();
        let graph_delta = screen_delta / h.view.scale;
        assert!(width > 200.0 + graph_delta.x * 0.5 && width <= 200.0 + graph_delta.x + 1.0);
        assert!(height > 120.0 + graph_delta.y * 0.5 && height <= 120.0 + graph_delta.y + 1.0);
        assert_eq!(
            h.snarl.get_node_info(id).unwrap().pos,
            node_pos,
            "the node must not move"
        );

        h.frame(vec![]);
        let grip = h.grip_on_screen(id);
        h.frame(vec![Event::PointerMoved(grip)]);
        for _ in 0..2 {
            h.press(grip, true);
            h.press(grip, false);
        }
        assert_eq!(h.snarl[id].size, None);
    }

    /// Node showing results, auto sized, settled (open animations finished).
    fn results_node(h: &mut Harness, zoom_out_steps: usize) -> NodeId {
        let mut node = GuiNode::new(h.registry.get("pagine_bianche").unwrap());
        node.status = Some(NodeEvent::Finished {
            outputs: vec![corrosint_core::graph::OutputPreview {
                name: "results",
                count: 20,
                items: (0..20).map(|i| format!("ESEMPIO MARIO {i}")).collect(),
            }],
            reports: vec![],
        });
        let id = h.snarl.insert_node(pos2(100.0, 100.0), node);
        // Let snarl do its initial placement before zooming.
        for _ in 0..3 {
            h.frame(vec![]);
        }
        for _ in 0..zoom_out_steps {
            h.frame(vec![
                Event::PointerMoved(pos2(300.0, 300.0)),
                Event::Zoom(1.0 / 1.2),
            ]);
        }
        for _ in 0..30 {
            h.frame(vec![]);
        }
        id
    }

    #[test]
    fn grip_follows_the_cursor_at_any_zoom_and_dpi() {
        for (zoom_out_steps, ppp) in [(3, 1.0), (6, 1.0), (2, 1.25), (4, 1.5)] {
            let mut h = Harness::new();
            h.ppp = ppp;
            let id = results_node(&mut h, zoom_out_steps);

            let start = h.grip_on_screen(id);
            assert!(
                Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)).contains(start),
                "zoom {}: the grip starts off screen at {start:?}",
                h.view.scale
            );
            h.frame(vec![Event::PointerMoved(start)]);
            h.press(start, true);
            let step = vec2(15.0, 10.0);
            for i in 1..=12 {
                let cursor = start + step * i as f32;
                h.frame(vec![Event::PointerMoved(cursor)]);
                // The grip is drawn before the frame's resize: one step behind.
                let lag = cursor - h.grip_on_screen(id);
                assert!(
                    (lag - step).length() < 1.0,
                    "zoom {} ppp {ppp} step {i}: grip lags {lag:?}",
                    h.view.scale
                );
            }
            h.press(start + step * 12.0, false);
        }
    }

    #[test]
    fn grip_catches_up_after_hitting_the_minimum_size() {
        let mut h = Harness::new();
        let id = results_node(&mut h, 3);

        let start = h.grip_on_screen(id);
        h.frame(vec![Event::PointerMoved(start)]);
        h.press(start, true);
        // Far beyond the minimum size, then back past the starting point.
        let path = (1..=10)
            .map(|i| start - vec2(40.0, 30.0) * i as f32)
            .chain((1..=10).map(|i| start - vec2(400.0, 300.0) + vec2(43.0, 32.0) * i as f32));
        let mut cursor = start;
        for pos in path {
            cursor = pos;
            h.frame(vec![Event::PointerMoved(cursor)]);
        }
        h.frame(vec![Event::PointerMoved(cursor)]);
        let offset = cursor - h.grip_on_screen(id);
        assert!(
            offset.length() < 1.0,
            "grip is {offset:?} away from the cursor"
        );
        h.press(cursor, false);
    }

    #[test]
    fn text_fields_fit_their_content_or_fill_a_resized_node() {
        // Rect of the `url` field and of the node.
        let show = |url: &str, size: Option<[f32; 2]>| {
            let mut h = Harness::new();
            let mut node = GuiNode::new(h.registry.get("web_search").unwrap());
            node.instance
                .params
                .insert("url".to_owned(), ParamValue::Text(url.to_owned()));
            node.size = size;
            let id = h.snarl.insert_node(pos2(100.0, 100.0), node);
            for _ in 0..3 {
                h.frame(vec![]);
            }
            (h.field(id, "url"), h.view.node_rects[&id])
        };

        let (short, _) = show("https://a.it/?q={}", None);
        let (long, _) = show(
            &format!("https://www.google.com/search?q={{}}{}", "x".repeat(40)),
            None,
        );
        assert!(long.width() > short.width() + 40.0, "{short:?} {long:?}");
        assert!(long.width() <= BODY_MAX_WIDTH);

        let (field, node) = show("https://a.it/?q={}", Some([450.0, 60.0]));
        assert!(
            (field.width() - short.width()).abs() < 1.0,
            "{field:?} should fit its content, not the node width"
        );
        assert!(field.width() <= BODY_MAX_WIDTH);
        assert!(
            field.right() <= node.right() + 1.0,
            "{field:?} overflows {node:?}"
        );
    }

    #[test]
    fn direct_input_editors_align_with_parameter_labels_and_hide_when_wired() {
        let mut h = Harness::new();
        let text = h.registry.get("text").unwrap();
        let integer = h.registry.get("integer").unwrap();
        let pagine = Arc::clone(h.registry.get("pagine_bianche").unwrap());
        let max_results = pagine.param_input(1);
        let text_node = h.snarl.insert_node(pos2(100.0, 100.0), GuiNode::new(text));
        let integer_node = h
            .snarl
            .insert_node(pos2(500.0, 100.0), GuiNode::new(integer));
        let target = h
            .snarl
            .insert_node(pos2(100.0, 300.0), GuiNode::new(&pagine));
        for _ in 0..3 {
            h.frame(vec![]);
        }

        let rows = &h.view.fields[&target];
        assert_eq!(
            rows.iter().map(|row| row.name).collect::<Vec<_>>(),
            ["query", "location", "mode", "max_results"]
        );
        assert!(rows.iter().all(|row| row.field.is_some()));
        let label_x = rows[0].label.left();
        assert!(
            rows.iter()
                .all(|row| (row.label.left() - label_x).abs() < 0.1),
            "input and parameter labels should align: {rows:?}"
        );

        let name_input = h.snarl[target].input_pin(0).unwrap();
        assert!(connect(
            &h.registry,
            &mut h.snarl,
            OutPinId {
                node: text_node,
                output: 0,
            },
            InPinId {
                node: target,
                input: name_input,
            },
        ));
        let max_results_input = h.snarl[target].input_pin(max_results).unwrap();
        assert!(connect(
            &h.registry,
            &mut h.snarl,
            OutPinId {
                node: integer_node,
                output: 0,
            },
            InPinId {
                node: target,
                input: max_results_input,
            },
        ));
        for _ in 0..3 {
            h.frame(vec![]);
        }

        let rows = &h.view.fields[&target];
        assert!(
            rows.iter()
                .find(|row| row.name == "query")
                .unwrap()
                .field
                .is_none()
        );
        assert!(
            rows.iter()
                .find(|row| row.name == "location")
                .unwrap()
                .field
                .is_some()
        );
        assert!(
            rows.iter()
                .find(|row| row.name == "max_results")
                .unwrap()
                .field
                .is_none()
        );
    }

    #[test]
    fn resizing_a_node_with_string_inputs_keeps_the_grip_under_the_cursor() {
        let mut h = Harness::new();
        h.view.viewport = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        h.view.request = Some(ViewRequest::ActualSizeCentered);
        let mut node = GuiNode::new(h.registry.get("web_search").unwrap());
        node.size = Some([450.0, 160.0]);
        let id = h.snarl.insert_node(pos2(100.0, 100.0), node);
        for _ in 0..3 {
            h.frame(vec![]);
        }

        let start = h.grip_on_screen(id);
        h.frame(vec![Event::PointerMoved(start)]);
        h.press(start, true);
        let step = vec2(15.0, 10.0);
        for i in 1..=8 {
            let cursor = start + step * i as f32;
            h.frame(vec![Event::PointerMoved(cursor)]);
            let lag = cursor - h.grip_on_screen(id);
            assert!((lag - step).length() < 1.0, "step {i}: grip lags {lag:?}");
        }
        h.press(start + step * 8.0, false);
    }

    #[test]
    fn double_clicking_the_title_renames_the_node() {
        let mut h = Harness::new();
        let text = h.registry.get("text").unwrap();
        let id = h.snarl.insert_node(pos2(100.0, 100.0), GuiNode::new(text));
        for _ in 0..3 {
            h.frame(vec![]);
        }

        h.double_click(h.title_on_screen(id));
        h.frame(vec![]);
        h.frame(vec![Event::Text("Name".into())]);
        h.key(Key::Enter);
        h.frame(vec![]);
        assert_eq!(h.snarl[id].instance.label.as_deref(), Some("Name"));
        assert!(h.view.rename.is_none());

        // Escape keeps the previous label.
        h.double_click(h.title_on_screen(id));
        h.frame(vec![]);
        h.frame(vec![Event::Text("Other".into())]);
        h.key(Key::Escape);
        h.frame(vec![]);
        assert_eq!(h.snarl[id].instance.label.as_deref(), Some("Name"));
        assert!(h.view.rename.is_none());
    }

    #[test]
    fn dragging_the_title_moves_the_node() {
        let mut h = Harness::new();
        let text = h.registry.get("text").unwrap();
        let id = h.snarl.insert_node(pos2(100.0, 100.0), GuiNode::new(text));
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let start_pos = h.snarl.get_node_info(id).unwrap().pos;

        let start = h.title_on_screen(id);
        h.frame(vec![Event::PointerMoved(start)]);
        h.press(start, true);
        for step in 1..=10 {
            h.frame(vec![Event::PointerMoved(
                start + vec2(8.0, 5.0) * step as f32,
            )]);
        }
        h.press(start + vec2(80.0, 50.0), false);

        let moved = h.snarl.get_node_info(id).unwrap().pos - start_pos;
        assert!(moved.length() > 40.0, "the node moved by {moved:?}");
    }

    #[test]
    fn startup_is_at_actual_size_and_fit_shows_every_node() {
        let mut h = Harness::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
        h.view.viewport = screen;
        let text = h.registry.get("text").unwrap();
        let left = h.snarl.insert_node(pos2(0.0, 0.0), GuiNode::new(text));
        let right = h.snarl.insert_node(pos2(3000.0, 500.0), GuiNode::new(text));

        h.view.request = Some(ViewRequest::ActualSizeCentered);
        for _ in 0..5 {
            h.frame(vec![]);
        }
        assert_eq!(h.view.scale, 1.0);
        assert_eq!(h.view.request, None);

        h.view.request = Some(ViewRequest::Fit);
        for _ in 0..3 {
            h.frame(vec![]);
        }
        assert!(h.view.scale < 1.0);
        let (shown, _) = h.view.last.unwrap();
        for node in [left, right] {
            let rect = shown * h.view.node_rects[&node];
            assert!(
                screen.contains_rect(rect),
                "{node:?} at {rect:?} is off screen"
            );
        }
    }
}
