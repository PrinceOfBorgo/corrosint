use {
    crate::{
        example::example_graph,
        graph::{GuiSnarl, prune, snapshot},
        style::GuiStyle,
        viewer::{OsintViewer, ViewRequest, ViewState},
    },
    eframe::{App, CreationContext},
    egui_snarl::{NodeId, Snarl, ui::SnarlStyle},
    osint_core::{
        graph::{NodeEvent, Registry, execute},
        nodes,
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

pub struct OsintApp {
    registry: Arc<Registry>,
    snarl: GuiSnarl,
    snarl_style: SnarlStyle,
    style: GuiStyle,
    view: ViewState,
    runtime: tokio::runtime::Runtime,
    events_tx: Sender<RunEvent>,
    events_rx: Receiver<RunEvent>,
}

impl OsintApp {
    pub fn new(cx: &CreationContext) -> Self {
        egui_extras::install_image_loaders(&cx.egui_ctx);

        fn load<T: serde::de::DeserializeOwned>(cx: &CreationContext, key: &str) -> Option<T> {
            serde_json::from_str(&cx.storage?.get_string(key)?).ok()
        }

        let registry = Arc::new(nodes::registry());
        let mut snarl: GuiSnarl = load::<GuiSnarl>(cx, GRAPH_KEY)
            .filter(|snarl| snarl.nodes().next().is_some())
            .unwrap_or_else(|| example_or_empty(&registry));
        prune(&registry, &mut snarl);

        let (events_tx, events_rx) = channel();
        let mut view = ViewState::default();
        view.request = Some(ViewRequest::ActualSizeCentered);

        OsintApp {
            registry,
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
        let registry = Arc::clone(&self.registry);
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
                    self.registry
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
}

impl App for OsintApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.apply_events();
        let ctx = ui.ctx().clone();
        let mut run_requests = Vec::new();

        egui::Panel::top("top_panel").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Load example").clicked() {
                        self.snarl = example_or_empty(&self.registry);
                        self.view.request = Some(ViewRequest::ActualSizeCentered);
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
                egui::CollapsingHeader::new("Colors")
                    .default_open(true)
                    .show(ui, |ui| self.style.ui(ui, &self.registry));
                egui::CollapsingHeader::new("Graph style").show(ui, |ui| {
                    egui_probe::Probe::new(&mut self.snarl_style).show(ui);
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            self.view.pixels_per_point = ui.ctx().pixels_per_point();
            self.view.viewport = ui.max_rect();
            let mut viewer =
                OsintViewer::new(&self.registry, &self.style, &self.snarl_style, &mut self.view);
            self.snarl
                .show(&mut viewer, &self.snarl_style, egui::Id::new("snarl"), ui);
            run_requests = std::mem::take(&mut viewer.run_requests);
        });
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
