//! Purely stylistic GUI configuration. Colors are derived automatically from
//! type and category names; entries here only override them.

use {
    egui::{
        Color32, Ui,
        ecolor::{Hsva, linear_f32_from_gamma_u8},
    },
    corrosint_core::graph::{ItemType, Registry},
    serde::{Deserialize, Serialize},
    std::collections::{BTreeMap, BTreeSet},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiStyle {
    /// Pin and wire colors keyed by data type or capability name.
    pub type_colors: BTreeMap<String, Color32>,
    /// Header colors keyed by node category.
    pub category_colors: BTreeMap<String, Color32>,
    pub generic_color: Color32,
    pub unknown_color: Color32,
    pub running_color: Color32,
    pub success_color: Color32,
    pub error_color: Color32,
    /// Opacity of the category color in node headers.
    pub header_tint: f32,
}

impl Default for GuiStyle {
    fn default() -> Self {
        let type_colors = [
            ("Text", Color32::from_rgb(64, 192, 176)),
            ("Address", Color32::from_rgb(64, 160, 224)),
            ("Google Maps client", Color32::from_rgb(132, 80, 24)),
            ("Position", Color32::from_rgb(128, 64, 192)),
            ("Located address", Color32::from_rgb(128, 64, 192)),
            ("Locality", Color32::from_rgb(160, 96, 208)),
        ];
        Self {
            type_colors: type_colors
                .into_iter()
                .map(|(name, color)| (name.to_owned(), color))
                .collect(),
            category_colors: BTreeMap::new(),
            generic_color: Color32::from_gray(176),
            unknown_color: Color32::from_rgb(200, 40, 40),
            running_color: Color32::from_rgb(230, 180, 40),
            success_color: Color32::from_rgb(80, 180, 80),
            error_color: Color32::from_rgb(220, 70, 70),
            header_tint: 0.35,
        }
    }
}

impl GuiStyle {
    pub fn type_color(&self, name: &str) -> Color32 {
        self.type_colors
            .get(name)
            .copied()
            .unwrap_or_else(|| auto_color(name, 0.55, 0.85))
    }

    pub fn item_color(&self, item: ItemType) -> Color32 {
        match item {
            ItemType::Generic => self.generic_color,
            item => self.type_color(item.name()),
        }
    }

    pub fn category_color(&self, category: &str) -> Color32 {
        self.category_colors
            .get(category)
            .copied()
            .unwrap_or_else(|| auto_color(category, 0.45, 0.6))
    }

    /// Opaque header fill: `base` tinted with the category color.
    pub fn header_fill(&self, base: Color32, category_color: Color32) -> Color32 {
        base.to_opaque()
            .lerp_to_gamma(category_color.to_opaque(), self.header_tint.clamp(0.0, 1.0))
    }

    /// Editor for every type, capability and category known to the registry.
    pub fn ui(&mut self, ui: &mut Ui, registry: &Registry) {
        let mut types = BTreeSet::new();
        for node_type in registry.iter() {
            for port in node_type.inputs().iter().chain(node_type.outputs()) {
                if port.ty.item != ItemType::Generic {
                    types.insert(port.ty.item.name());
                }
            }
        }

        ui.strong("Types");
        for name in types {
            let color = self.type_color(name);
            color_row(ui, name, color, &mut self.type_colors);
        }
        ui.horizontal(|ui| {
            ui.color_edit_button_srgba(&mut self.generic_color);
            ui.label("Generic (unbound)");
        });

        ui.separator();
        ui.strong("Categories");
        for category in registry.categories() {
            let color = self.category_color(category);
            color_row(ui, category, color, &mut self.category_colors);
        }
        ui.add(egui::Slider::new(&mut self.header_tint, 0.0..=1.0).text("Header tint"));

        ui.separator();
        ui.strong("Status");
        for (label, color) in [
            ("Running", &mut self.running_color),
            ("Success", &mut self.success_color),
            ("Error", &mut self.error_color),
        ] {
            ui.horizontal(|ui| {
                ui.color_edit_button_srgba(color);
                ui.label(label);
            });
        }

        ui.separator();
        if ui.button("Reset colors").clicked() {
            *self = Self::default();
        }
    }
}

fn color_row(ui: &mut Ui, name: &str, mut color: Color32, overrides: &mut BTreeMap<String, Color32>) {
    ui.horizontal(|ui| {
        if ui.color_edit_button_srgba(&mut color).changed() {
            overrides.insert(name.to_owned(), color);
        }
        ui.label(name);
    });
}

/// Black or white, whichever reads better on `background` (WCAG contrast).
pub fn contrast_text(background: Color32) -> Color32 {
    let [r, g, b, _] = background.to_opaque().to_array();
    let luminance = 0.2126 * linear_f32_from_gamma_u8(r)
        + 0.7152 * linear_f32_from_gamma_u8(g)
        + 0.0722 * linear_f32_from_gamma_u8(b);
    // Contrast ratios against white and black are equal at L ≈ 0.179.
    if luminance > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Stable color derived from a name, so new types get a color automatically.
fn auto_color(name: &str, saturation: f32, value: f32) -> Color32 {
    // FNV-1a: stable across runs and platforms.
    let hash = name
        .bytes()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ byte as u64).wrapping_mul(0x100000001b3)
        });
    let hue = (hash % 360) as f32 / 360.0;
    Hsva::new(hue, saturation, value, 1.0).into()
}
