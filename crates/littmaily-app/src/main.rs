#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod app;
mod config;
mod core;
mod hub;
mod motion;
mod render;
mod scene;
mod theme;
mod ui;

fn main() -> eframe::Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=error,reqwest=warn,async_imap=warn,naga=warn,wgpu_hal=warn,wgpu_core=warn".into()),
        )
        .init();
    tracing::info!("Littmaily booting");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_title("Littmaily"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            present_mode: wgpu::PresentMode::Fifo,
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "Littmaily",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
