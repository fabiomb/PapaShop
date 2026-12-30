use crate::image_ops;
use eframe::egui::{self, Color32, RichText, Vec2};
use image::RgbaImage;
use std::path::PathBuf;

/// State for the simple JPG quality dialog shown on "Guardar como" (.jpg).
pub struct JpgQualityDialog {
    pub tab_index: usize,
    pub target_path: PathBuf,
    pub quality: u8,
    pub has_transparency: bool,
    pub after_save: AfterSaveAction,
    cached_quality: u8,
    cached_size_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterSaveAction {
    None,
    CloseTab(usize),
    ContinueExit,
}

pub enum JpgDialogOutcome {
    Open,
    Confirm {
        tab_index: usize,
        path: PathBuf,
        quality: u8,
        after_save: AfterSaveAction,
    },
    Cancel,
}

impl JpgQualityDialog {
    pub fn new(
        tab_index: usize,
        target_path: PathBuf,
        initial_quality: u8,
        image: &RgbaImage,
        after_save: AfterSaveAction,
    ) -> Self {
        let q = initial_quality.clamp(1, 100);
        let has_transparency = image_ops::has_transparency(image);
        let size = image_ops::estimate_jpeg_bytes(image, q);
        Self {
            tab_index,
            target_path,
            quality: q,
            has_transparency,
            after_save,
            cached_quality: q,
            cached_size_bytes: size,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, image: &RgbaImage) -> JpgDialogOutcome {
        if self.cached_quality != self.quality {
            self.cached_size_bytes = image_ops::estimate_jpeg_bytes(image, self.quality);
            self.cached_quality = self.quality;
        }

        let mut outcome = JpgDialogOutcome::Open;

        // Dim background behind modal
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("jpg_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            });

        let file_name = self
            .target_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("imagen.jpg");

        egui::Window::new("Calidad de imagen JPG")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(470.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Archivo: {file_name}"))
                        .size(16.0)
                        .color(Color32::from_rgb(200, 210, 225)),
                );
                ui.add_space(12.0);

                ui.label(
                    RichText::new("Elegí la calidad del archivo JPG:")
                        .size(17.0)
                        .strong(),
                );
                ui.add_space(8.0);

                // Quick 1-click presets for easy selection
                ui.horizontal(|ui| {
                    let presets = [
                        ("Liviana (65%)", 65u8),
                        ("Buena (85%)", 85u8),
                        ("Máxima (95%)", 95u8),
                    ];
                    for (label, val) in presets {
                        let selected = self.quality == val;
                        let btn = egui::Button::new(
                            RichText::new(label).size(15.0).color(Color32::WHITE),
                        )
                        .min_size(Vec2::new(136.0, 38.0))
                        .fill(if selected {
                            Color32::from_rgb(45, 115, 200)
                        } else {
                            Color32::from_rgb(56, 60, 68)
                        });
                        if ui.add(btn).clicked() {
                            self.quality = val;
                        }
                    }
                });

                ui.add_space(14.0);

                // Slider + large +/- buttons
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                .min_size(Vec2::new(38.0, 36.0)),
                        )
                        .clicked()
                    {
                        self.quality = self.quality.saturating_sub(5).max(10);
                    }

                    ui.spacing_mut().slider_width = 270.0;
                    ui.add(
                        egui::Slider::new(&mut self.quality, 10..=100)
                            .suffix("%")
                            .clamping(egui::SliderClamping::Always),
                    );

                    if ui
                        .add(
                            egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                .min_size(Vec2::new(38.0, 36.0)),
                        )
                        .clicked()
                    {
                        self.quality = (self.quality + 5).min(100);
                    }
                });

                ui.add_space(10.0);

                // Live file size estimate
                let size_str = image_ops::format_file_size(self.cached_size_bytes);
                ui.label(
                    RichText::new(format!("Tamaño aproximado del archivo: {size_str}"))
                        .size(16.0)
                        .color(Color32::from_rgb(150, 220, 170)),
                );

                if self.has_transparency {
                    ui.add_space(10.0);
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(72, 56, 28))
                        .corner_radius(6.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    "Aviso: Esta imagen tiene zonas transparentes. El formato JPG no guarda transparencia, así que el fondo quedará blanco.",
                                )
                                .size(14.5)
                                .color(Color32::from_rgb(255, 226, 150)),
                            );
                        });
                }

                ui.add_space(18.0);
                ui.separator();
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    let save_btn = egui::Button::new(
                        RichText::new("Guardar JPG")
                            .size(17.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(38, 138, 72))
                    .min_size(Vec2::new(175.0, 44.0));

                    if ui.add(save_btn).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        outcome = JpgDialogOutcome::Confirm {
                            tab_index: self.tab_index,
                            path: self.target_path.clone(),
                            quality: self.quality,
                            after_save: self.after_save,
                        };
                    }

                    ui.add_space(12.0);

                    let cancel_btn = egui::Button::new(RichText::new("Cancelar").size(16.0))
                        .min_size(Vec2::new(130.0, 44.0));
                    if ui.add(cancel_btn).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        outcome = JpgDialogOutcome::Cancel;
                    }
                });
                ui.add_space(4.0);
            });

        outcome
    }
}

/// Modal asking whether to save changes before closing a tab or exiting the app.
#[derive(Debug, Clone)]
pub enum UnsavedPrompt {
    CloseTab {
        tab_index: usize,
        name: String,
    },
    CloseApp {
        dirty_names: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedOutcome {
    Open,
    Save,
    Discard,
    Cancel,
}

impl UnsavedPrompt {
    pub fn show(&self, ctx: &egui::Context) -> UnsavedOutcome {
        let mut outcome = UnsavedOutcome::Open;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("unsaved_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_black_alpha(160));
            });

        egui::Window::new("Cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(490.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                match self {
                    Self::CloseTab { name, .. } => {
                        ui.label(
                            RichText::new(format!(
                                "¿Querés guardar los cambios en «{name}» antes de cerrar?"
                            ))
                            .size(18.0)
                            .strong(),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Si cerrás sin guardar, se perderán los cambios hechos en esta foto.")
                                .size(15.0)
                                .color(Color32::from_rgb(200, 205, 215)),
                        );
                    }
                    Self::CloseApp { dirty_names } => {
                        ui.label(
                            RichText::new("Tenés imágenes con cambios sin guardar:")
                                .size(18.0)
                                .strong(),
                        );
                        ui.add_space(8.0);
                        for name in dirty_names {
                            ui.label(
                                RichText::new(format!("  •  {name}"))
                                    .size(16.0)
                                    .color(Color32::from_rgb(255, 175, 65)),
                            );
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("¿Querés guardarlas antes de salir de PapaShop?")
                                .size(15.5)
                                .color(Color32::from_rgb(205, 210, 220)),
                        );
                    }
                }

                ui.add_space(18.0);
                ui.separator();
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    let save_label = match self {
                        Self::CloseTab { .. } => "Guardar",
                        Self::CloseApp { .. } => "Guardar todo y salir",
                    };
                    let discard_label = match self {
                        Self::CloseTab { .. } => "No guardar",
                        Self::CloseApp { .. } => "Salir sin guardar",
                    };

                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(save_label)
                                    .size(16.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(38, 138, 72))
                            .min_size(Vec2::new(150.0, 44.0)),
                        )
                        .clicked()
                    {
                        outcome = UnsavedOutcome::Save;
                    }

                    ui.add_space(8.0);

                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(discard_label)
                                    .size(16.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(175, 58, 58))
                            .min_size(Vec2::new(145.0, 44.0)),
                        )
                        .clicked()
                    {
                        outcome = UnsavedOutcome::Discard;
                    }

                    ui.add_space(8.0);

                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancelar").size(16.0))
                                .min_size(Vec2::new(110.0, 44.0)),
                        )
                        .clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        outcome = UnsavedOutcome::Cancel;
                    }
                });
                ui.add_space(4.0);
            });

        outcome
    }
}

/// Simple readable error modal.
pub fn show_error_dialog(ctx: &egui::Context, message: &str) -> bool {
    let mut dismissed = false;
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("error_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_response(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(150));
        });

    egui::Window::new("Aviso")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(440.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(message).size(16.0));
            ui.add_space(16.0);
            if ui
                .add(
                    egui::Button::new(RichText::new("Entendido").size(16.0).strong())
                        .min_size(Vec2::new(130.0, 42.0)),
                )
                .clicked()
                || ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
            {
                dismissed = true;
            }
            ui.add_space(4.0);
        });
    dismissed
}
