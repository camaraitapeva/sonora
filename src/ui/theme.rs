use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Visuals};

// Paleta neutra profunda inspirada em ferramentas desktop nativas (Zed / Linear / Ableton).
pub const BG_ROOT: Color32 = Color32::from_rgb(18, 19, 22); // #121316
pub const BG_SURFACE: Color32 = Color32::from_rgb(24, 26, 31); // #181A1F
pub const BG_EXTREME: Color32 = Color32::from_rgb(13, 14, 16); // #0D0E10
pub const BG_ELEVATED: Color32 = Color32::from_rgb(32, 35, 42); // #20232A
pub const BG_HOVER: Color32 = Color32::from_rgb(40, 44, 53); // #282C35
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 41, 48); // #262930

// Cor funcional única para foco, seleção ativa e ação primária.
pub const ACCENT_BLUE: Color32 = Color32::from_rgb(37, 99, 235); // #2563EB
pub const ACCENT_BLUE_TEXT: Color32 = Color32::from_rgb(147, 197, 253); // #93C5FD

// Semântica restrita.
pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(16, 185, 129); // #10B981
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
pub const ACCENT_RED: Color32 = Color32::from_rgb(239, 68, 68); // #EF4444

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 237, 242);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(142, 149, 162);

pub fn apply_sonora_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG_ROOT;
    visuals.window_fill = BG_SURFACE;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.extreme_bg_color = BG_EXTREME;
    visuals.code_bg_color = BG_EXTREME;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(4);
    visuals.menu_corner_radius = CornerRadius::same(4);
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow {
        offset: [0, 2],
        blur: 6,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };

    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.widgets.active.weak_bg_fill = ACCENT_BLUE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(3);

    visuals.widgets.open.bg_fill = BG_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.corner_radius = CornerRadius::same(3);

    visuals.selection.bg_fill = ACCENT_BLUE;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = Margin::same(8);
    style.spacing.indent = 14.0;
    ctx.set_style(style);
}

/// Frame plano para barras e painéis laterais acoplados (`TopBottomPanel` / `SidePanel`).
pub fn docked_panel_frame(margin: Margin) -> egui::Frame {
    egui::Frame::new().fill(BG_SURFACE).inner_margin(margin)
}

/// Frame enxuto para seções que exigem contêiner explícito (ex.: relatório técnico).
pub fn section_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::same(8))
}

/// Frame de superfície extrema (`#0D0E10`) para áreas de drop ou inputs em destaque.
pub fn well_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_EXTREME)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::same(8))
}

pub fn banner_frame(accent: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            26,
        ))
        .stroke(Stroke::new(1.0_f32, accent))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(10, 6))
}

/// Badge técnico compacto com geometria nítida (3 px) e alto contraste no texto azul.
pub fn badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    badge_text(ui, egui::RichText::new(label), color);
}

/// Badge técnico que aceita `RichText` (ex.: `.monospace()` para versões/RAM/GPU).
pub fn badge_text(ui: &mut egui::Ui, rich: egui::RichText, color: Color32) {
    let text_color = if color == ACCENT_BLUE {
        ACCENT_BLUE_TEXT
    } else {
        color
    };
    let frame = egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            30,
        ))
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(6, 2));
    frame.show(ui, |ui| {
        ui.label(rich.size(11.0).color(text_color).strong());
    });
}
