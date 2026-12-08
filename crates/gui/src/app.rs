use {
    crate::{
        example::example_graph,
        graph::{GuiSnarl, prune, snapshot},
        style::GuiStyle,
        viewer::{CorrosintViewer, ViewRequest, ViewState},
    },
    eframe::{App, CreationContext},
    egui_snarl::{NodeId, Snarl, ui::SnarlStyle},
    corrosint_core::{
        graph::{Graph, NodeEvent, Registry, execute},
        script::{self, Scripts},
    },
    std::sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
};

const GRAPH_KEY: &str = "graph";
const SNARL_STYLE_KEY: &str = "snarl_style";
const GUI_STYLE_KEY: &str = "gui_style";

enum RunEvent {
    Node(NodeId, NodeEvent),
    /// The worker task crashed: running nodes will never finish.
    Aborted(String),
}

fn example_or_empty(registry: &Registry) -> GuiSnarl {
    example_graph(registry).unwrap_or_else(|error| {
        eprintln!("failed to build the example graph: {error:#}");
        Snarl::new()
    })
}

pub struct CorrosintApp {
    scripts: Scripts,
    snarl: GuiSnarl,
    snarl_style: SnarlStyle,
    style: GuiStyle,
    view: ViewState,
    runtime: tokio::runtime::Runtime,
    events_tx: Sender<RunEvent>,
    events_rx: Receiver<RunEvent>,
}

impl CorrosintApp {
    pub fn new(cx: &CreationContext) -> Self {
        egui_extras::install_image_loaders(&cx.egui_ctx);

        fn load<T: serde::de::DeserializeOwned>(cx: &CreationContext, key: &str) -> Option<T> {
            serde_json::from_str(&cx.storage?.get_string(key)?).ok()
        }

        let scripts = Scripts::load(script::default_dir());
        print_errors(&scripts);
        let registry = scripts.registry();
        let mut snarl: GuiSnarl = load::<GuiSnarl>(cx, GRAPH_KEY)
            .filter(|snarl| snarl.nodes().next().is_some())
            .unwrap_or_else(|| example_or_empty(registry));
        prune(registry, &mut snarl);

        let (events_tx, events_rx) = channel();
        let mut view = ViewState::default();
        view.request = Some(ViewRequest::ActualSizeCentered);

        CorrosintApp {
            scripts,
            snarl,
            snarl_style: load(cx, SNARL_STYLE_KEY).unwrap_or_else(SnarlStyle::new),
            style: load(cx, GUI_STYLE_KEY).unwrap_or_default(),
            view,
            runtime: tokio::runtime::Runtime::new().expect("failed to start the tokio runtime"),
            events_tx,
            events_rx,
        }
    }

    /// Executes `targets` and their dependencies in the background.
    fn run(&mut self, targets: Vec<NodeId>, ctx: &egui::Context) {
        if targets.is_empty() {
            return;
        }

        let graph = snapshot(&self.snarl);
        let registry = Arc::clone(self.scripts.registry());
        let tx = self.events_tx.clone();
        let repaint = ctx.clone();
        let task = self.runtime.spawn(async move {
            execute(&registry, &graph, &targets, |id, event| {
                let _ = tx.send(RunEvent::Node(id, event));
                repaint.request_repaint();
            })
            .await;
        });

        let tx = self.events_tx.clone();
        let repaint = ctx.clone();
        self.runtime.spawn(async move {
            if let Err(error) = task.await {
                let _ = tx.send(RunEvent::Aborted(error.to_string()));
                repaint.request_repaint();
            }
        });
    }

    /// Sinks if there are any, every node otherwise.
    fn run_all(&mut self, ctx: &egui::Context) {
        let ids = |sinks_only: bool| -> Vec<NodeId> {
            self.snarl
                .nodes_ids_data()
                .filter(|(_, node)| {
                    self.scripts.registry()
                        .get(&node.value.instance.kind)
                        .is_some_and(|t| !sinks_only || t.is_sink())
                })
                .map(|(id, _)| id)
                .collect()
        };
        let sinks = ids(true);
        let targets = if sinks.is_empty() { ids(false) } else { sinks };
        self.run(targets, ctx);
    }

    fn apply_events(&mut self) {
        while let Ok(event) = self.events_rx.try_recv() {
            match event {
                RunEvent::Node(id, event) => {
                    if let Some(node) = self.snarl.get_node_mut(id) {
                        node.status = Some(event);
                    }
                }
                RunEvent::Aborted(error) => {
                    for node in self.snarl.nodes_mut() {
                        if matches!(node.status, Some(NodeEvent::Started)) {
                            node.status = Some(NodeEvent::Failed(format!("aborted: {error}")));
                        }
                    }
                }
            }
        }
    }

    /// Picks up script changes. Running nodes finish with the old scripts.
    fn reload_scripts(&mut self) {
        self.scripts = self.scripts.reload();
        print_errors(&self.scripts);
        prune(self.scripts.registry(), &mut self.snarl);
    }

    /// Returns whether a reload was requested.
    fn scripts_ui(&self, ui: &mut egui::Ui) -> bool {
        ui.label(egui::RichText::new(self.scripts.dir().display().to_string()).monospace())
            .on_hover_text("Set CORROSINT_SCRIPTS to use another directory");
        ui.label(format!("{} node types", self.scripts.registry().iter().count()));
        let reload = ui
            .button("⟳ Reload scripts")
            .on_hover_text("Load the scripts again (F5)")
            .clicked();

        let errors = self.scripts.errors();
        if !errors.is_empty() {
            ui.separator();
            ui.colored_label(self.style.error_color, format!("{} broken scripts", errors.len()))
                .on_hover_text("Node types of a broken script keep their last working version");
            for error in errors {
                let path = error.path.strip_prefix(self.scripts.dir()).unwrap_or(&error.path);
                ui.strong(path.display().to_string());
                ui.add(egui::Label::new(&error.message).wrap().selectable(true));
            }
        }
        reload
    }
}

fn print_errors(scripts: &Scripts) {
    for error in scripts.errors() {
        eprintln!("script error: {error}");
    }
}

fn clear_stale_results(before: &Graph<NodeId>, snarl: &mut GuiSnarl) {
    let after = snapshot(snarl);
    let changed = before.wires != after.wires
        || before.nodes.len() != after.nodes.len()
        || before.nodes.iter().any(|(id, old)| {
            after.nodes.get(id).is_none_or(|new| {
                old.kind != new.kind
                    || old.input_values != new.input_values
                    || old.params != new.params
            })
        });
    if changed {
        for node in snarl.nodes_mut() {
            node.status = None;
        }
    }
}

impl App for CorrosintApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.apply_events();
        let graph_before = snapshot(&self.snarl);
        let ctx = ui.ctx().clone();
        let mut run_requests = Vec::new();
        let mut reload = ui.input(|input| input.key_pressed(egui::Key::F5));

        egui::Panel::top("top_panel").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Load example").clicked() {
                        self.snarl = example_or_empty(self.scripts.registry());
                        self.view.request = Some(ViewRequest::ActualSizeCentered);
                        ui.close();
                    }
                    if ui.button("Reload scripts (F5)").clicked() {
                        reload = true;
                        ui.close();
                    }
                    if ui.button("Quit").clicked() {
                        ui.send_viewport_cmd(egui::ViewportCommand::Close)
                    }
                });
                ui.add_space(16.0);

                egui::widgets::global_theme_preference_switch(ui);

                if ui
                    .button("▶ Run all")
                    .on_hover_text("Run every output node (or every node if there are none)")
                    .clicked()
                {
                    self.run_all(&ctx);
                }

                if ui.button("Clear results").clicked() {
                    for node in self.snarl.nodes_mut() {
                        node.status = None;
                    }
                }

                if ui.button("Clear all").clicked() {
                    self.snarl = Snarl::new();
                }

                ui.add_space(16.0);
                if ui
                    .button(format!("Zoom {:.0}%", self.view.scale * 100.0))
                    .on_hover_text("Reset to 100%: text is sharpest at this zoom level")
                    .clicked()
                {
                    self.view.request = Some(ViewRequest::ActualSize);
                }
                if ui
                    .button("Fit")
                    .on_hover_text("Zoom to show the whole graph")
                    .clicked()
                {
                    self.view.request = Some(ViewRequest::Fit);
                }
            });
        });

        egui::Panel::left("style").show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::CollapsingHeader::new("Scripts")
                    .default_open(true)
                    .show(ui, |ui| reload |= self.scripts_ui(ui));
                egui::CollapsingHeader::new("Colors")
                    .default_open(true)
                    .show(ui, |ui| self.style.ui(ui, self.scripts.registry()));
                egui::CollapsingHeader::new("Graph style").show(ui, |ui| {
                    egui_probe::Probe::new(&mut self.snarl_style).show(ui);
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            self.view.pixels_per_point = ui.ctx().pixels_per_point();
            self.view.viewport = ui.max_rect();
            let mut viewer =
                CorrosintViewer::new(self.scripts.registry(), &self.style, &self.snarl_style, &mut self.view);
            self.snarl
                .show(&mut viewer, &self.snarl_style, egui::Id::new("snarl"), ui);
            run_requests = std::mem::take(&mut viewer.run_requests);
        });
        if reload {
            self.reload_scripts();
        }
        clear_stale_results(&graph_before, &mut self.snarl);
        self.run(run_requests, &ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let mut save = |key: &str, value: Result<String, serde_json::Error>| {
            if let Ok(value) = value {
                storage.set_string(key, value);
            }
        };
        save(GRAPH_KEY, serde_json::to_string(&self.snarl));
        save(SNARL_STYLE_KEY, serde_json::to_string(&self.snarl_style));
        save(GUI_STYLE_KEY, serde_json::to_string(&self.style));
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::graph::{GuiNode, bundled_registry, connect},
        egui::pos2,
        egui_snarl::{InPinId, OutPinId},
    };

    #[test]
    fn disconnecting_an_input_clears_stale_results() {
        let registry = bundled_registry();
        let mut snarl = GuiSnarl::new();
        let source = snarl.insert_node(pos2(0.0, 0.0), GuiNode::new(registry.get("text").unwrap()));
        let target = snarl.insert_node(
            pos2(100.0, 0.0),
            GuiNode::new(registry.get("pagine_bianche").unwrap()),
        );
        let from = OutPinId { node: source, output: 0 };
        let to = InPinId {
            node: target,
            input: snarl[target].input_pin(0).unwrap(),
        };
        assert!(connect(&registry, &mut snarl, from, to));
        snarl[target].status = Some(NodeEvent::Finished {
            outputs: Vec::new(),
            reports: vec!["old search".to_owned()],
        });
        let before = snapshot(&snarl);

        snarl.disconnect(from, to);
        clear_stale_results(&before, &mut snarl);

        assert!(snarl[target].status.is_none());
    }
}
