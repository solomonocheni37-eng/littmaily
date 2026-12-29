//! Add account: postal setup window. Password goes to the OS keyring only.
use crate::app::App;
use crate::core::events::Cmd;
use crate::theme;

fn field_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    reserve: f32,
    password: bool,
) {
    ui.horizontal(|ui| {
        let (label_rect, _) =
            ui.allocate_exact_size(egui::vec2(92.0, 30.0), egui::Sense::hover());
        ui.painter().text(
            egui::pos2(label_rect.left(), label_rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            theme::DIM,
        );
        let input_w = (ui.available_width() - reserve).max(120.0);
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width((input_w - 16.0).max(80.0));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY)
                        .frame(false)
                        .password(password)
                        .text_color(theme::PAPER),
                );
            });
    });
}

fn server_row(
    ui: &mut egui::Ui,
    label: &str,
    host: &mut String,
    port: &mut String,
    host_hint: &str,
) {
    ui.horizontal(|ui| {
        let (label_rect, _) =
            ui.allocate_exact_size(egui::vec2(92.0, 30.0), egui::Sense::hover());
        ui.painter().text(
            egui::pos2(label_rect.left(), label_rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            theme::DIM,
        );
        let port_w = 72.0;
        let host_w = (ui.available_width() - port_w - 8.0).max(120.0);
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width((host_w - 16.0).max(80.0));
                ui.add(
                    egui::TextEdit::singleline(host)
                        .hint_text(host_hint)
                        .desired_width(f32::INFINITY)
                        .frame(false)
                        .text_color(theme::PAPER),
                );
            });
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width((port_w - 16.0).max(40.0));
                ui.add(
                    egui::TextEdit::singleline(port)
                        .hint_text("993")
                        .desired_width(f32::INFINITY)
                        .frame(false)
                        .text_color(theme::PAPER),
                );
            });
    });
}

fn setup_button(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
    strong: bool,
    enabled: bool,
) -> bool {
    let mut text = egui::RichText::new(label).size(12.0).color(fg);
    if strong {
        text = text.strong();
    }
    ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .fill(fill)
            .corner_radius(8.0)
            .min_size(egui::vec2(92.0, 30.0)),
    )
    .clicked()
}

impl App {
    pub(crate) fn draw_setup(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        if self.setup.is_none() {
            return;
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut discover = false;
        let mut connect = false;
        let mut cancel = esc
            && self
                .setup
                .as_ref()
                .map(|f| !f.busy)
                .unwrap_or(false);

        let win_w = (screen.width() - 48.0).clamp(440.0, 540.0);
        let win_h = (screen.height() - 48.0).clamp(420.0, 500.0);
        egui::Window::new("Add account")
            .id(egui::Id::new("setup-v1"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(screen.center() - egui::vec2(win_w, win_h) / 2.0)
            .fixed_size(egui::vec2(win_w, win_h))
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(14))
                    .stroke(egui::Stroke::new(1.0_f32, theme::SURFACE_HI)),
            )
            .show(ctx, |ui| {
                let Some(f) = &mut self.setup else { return };
                let (header, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 44.0),
                    egui::Sense::hover(),
                );
                {
                    let p = ui.painter();
                    let stamp =
                        egui::Rect::from_min_size(header.left_top(), egui::vec2(36.0, 36.0));
                    let inner = theme::stamp_frame(p, stamp, theme::PANEL);
                    theme::envelope_glyph(p, inner.shrink(7.0), theme::GOLD);
                    theme::postmark_ring(
                        p,
                        stamp.right_top() - egui::vec2(2.0, 2.0),
                        7.0,
                        theme::MINT,
                    );
                    p.text(
                        egui::pos2(header.left() + 48.0, header.top() + 3.0),
                        egui::Align2::LEFT_TOP,
                        "Add account",
                        egui::FontId::proportional(15.0),
                        theme::PAPER,
                    );
                    p.text(
                        egui::pos2(header.left() + 48.0, header.top() + 23.0),
                        egui::Align2::LEFT_TOP,
                        "Your password is stored in the OS keyring",
                        egui::FontId::proportional(11.0),
                        theme::DIM,
                    );
                }
                ui.add_space(10.0);
                field_row(ui, "Email", &mut f.email, "you@example.com", 0.0, false);
                ui.horizontal(|ui| {
                    let show = f.show_password;
                    field_row(
                        ui,
                        "Password",
                        &mut f.password,
                        "Password or app password",
                        64.0,
                        !show,
                    );
                    if setup_button(
                        ui,
                        if show { "Hide" } else { "Show" },
                        egui::Color32::TRANSPARENT,
                        theme::MUTED,
                        false,
                        true,
                    ) {
                        f.show_password = !f.show_password;
                    }
                });
                ui.add_space(6.0);
                let domain = f
                    .email
                    .trim()
                    .rsplit('@')
                    .next()
                    .unwrap_or("")
                    .to_lowercase();
                let hint = if domain == "gmail.com"
                    || domain == "googlemail.com"
                    || domain.contains("yahoo.")
                {
                    "Gmail and Yahoo need an app password, not your normal password."
                } else {
                    "Use Discover to fill the servers, or type them yourself."
                };
                ui.label(
                    egui::RichText::new(hint)
                        .size(11.0)
                        .color(theme::DIM),
                );
                ui.add_space(8.0);
                server_row(ui, "IMAP", &mut f.imap_host, &mut f.imap_port, "imap.example.com");
                server_row(ui, "SMTP", &mut f.smtp_host, &mut f.smtp_port, "smtp.example.com");
                ui.add_space(10.0);
                if let Some(status) = f.status.clone() {
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new(status)
                                    .size(11.5)
                                    .color(theme::MUTED),
                            );
                        });
                    ui.add_space(10.0);
                }
                ui.horizontal(|ui| {
                    if setup_button(ui, "Cancel", theme::SURFACE, theme::PAPER, false, !f.busy) {
                        cancel = true;
                    }
                    if f.busy {
                        ui.add(egui::Spinner::new().size(16.0).color(theme::GOLD));
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if setup_button(ui, "Connect", theme::MINT, theme::NIGHT, true, !f.busy) {
                                connect = true;
                            }
                            let can_discover = !f.busy && f.email.contains('@');
                            if setup_button(
                                ui,
                                "Discover",
                                theme::SURFACE,
                                theme::PAPER,
                                false,
                                can_discover,
                            ) {
                                discover = true;
                            }
                        },
                    );
                });
            });

        if cancel {
            self.setup = None;
            return;
        }
        if discover {
            if let Some(f) = &mut self.setup {
                let email = f.email.trim().to_string();
                if email.contains('@') && !email.starts_with('@') && !email.ends_with('@') {
                    f.busy = true;
                    f.status = Some("Looking up servers...".into());
                    self.core.send(Cmd::Discover { email });
                } else {
                    f.status = Some("Enter a valid email address first.".into());
                }
            }
        }
        if connect {
            if let Some(f) = &mut self.setup {
                let email = f.email.trim().to_string();
                let imap_port = f.imap_port.trim().parse::<u16>().unwrap_or(0);
                let smtp_port = f.smtp_port.trim().parse::<u16>().unwrap_or(0);
                if !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
                    f.status = Some("Enter a valid email address first.".into());
                } else if f.password.is_empty() {
                    f.status = Some("Enter your password or app password.".into());
                } else if f.imap_host.trim().is_empty() || f.smtp_host.trim().is_empty() {
                    f.status = Some("Fill both server hosts, or use Discover.".into());
                } else if imap_port == 0 || smtp_port == 0 {
                    f.status = Some("Ports must be numbers from 1 to 65535.".into());
                } else {
                    f.busy = true;
                    f.status = Some("Testing IMAP login...".into());
                    self.core.send(Cmd::AddAccount {
                        email,
                        password: f.password.clone(),
                        imap_host: f.imap_host.trim().to_string(),
                        imap_port,
                        smtp_host: f.smtp_host.trim().to_string(),
                        smtp_port,
                    });
                }
            }
        }
    }
}
