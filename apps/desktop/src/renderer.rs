use std::{
    cell::Cell,
    io::Write as _,
    path::Path,
    sync::{Arc, Mutex},
};

use eframe::{
    Renderer, egui,
    egui_wgpu::{WgpuSetup, WgpuSetupCreateNew},
    glow::HasContext as _,
    wgpu,
};

pub fn launch(path: &Path) -> eframe::Result {
    launch_with(path, None)
}

/// A database to open first: the alias's source and the user the integration API signed in.
pub(crate) type CompatStart = (crate::compat_database_ui::Source, String);

/// The main window on `path`; with `compat`, Open Database opens on that database first (signing in to an alias that
pub(crate) fn launch_with(path: &Path, compat: Option<CompatStart>) -> eframe::Result {
    use eframe::Error::{Glutin, NoGlutinConfigs, OpenGL};
    watch_log();
    let started = Cell::new(false);
    let setting = std::env::var("SAM_RENDERER").or_else(|err| match err {
        std::env::VarError::NotPresent => Ok("auto".to_owned()),
        err => Err(err),
    });
    match setting.as_deref() {
        Ok("glow") => run(path, Renderer::Glow, false, &started, &compat),
        Ok("wgpu") => run(path, Renderer::Wgpu, false, &started, &compat),
        Ok("software") => run(path, Renderer::Wgpu, true, &started, &compat),
        Ok("auto") => {
            match run(path, Renderer::Glow, false, &started, &compat) {
                Err(err @ (Glutin(_) | NoGlutinConfigs(..) | OpenGL(_))) if !started.get() => {
                    startup_log(path, &format!("Glow initialization failed ({err}). Trying wgpu."));
                    run(path, Renderer::Wgpu, false, &started, &compat)
                }
                result => result,
            }
        }
        _ => Err(eframe::Error::AppCreation(
            "SAM_RENDERER must be auto, glow, wgpu, or software".into(),
)),
    }
}

/// The window and taskbar icon: Sam Scheduler's mark at 64 px, as raw RGBA written by tools/icons/gen_app_icon.py
/// from the approved packaging/windows/sam-scheduler.ico (no image crate needed).
fn window_icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../../../packaging/windows/sam-scheduler-64.rgba").to_vec(), width: 64, height: 64 }
}

fn run(path: &Path, renderer: Renderer, software: bool, started: &Cell<bool>, compat: &Option<CompatStart>) -> eframe::Result {
    let mut options = eframe::NativeOptions {
        // The size, place and maximised state the window had when it was last closed (r23-import, C12).
        viewport: crate::window_memory::apply(
            egui::ViewportBuilder::default()
.with_inner_size([1440., 900.])
.with_min_inner_size([960., 640.])
.with_icon(Arc::new(window_icon())),
),
        centered: true,
        window_builder: Some(Box::new(crate::window_memory::on_screen)),
        renderer,
        // eframe reuses the event loop for the second attempt.
        run_and_return: true,
..Default::default()
    };
    if renderer == Renderer::Wgpu {
        options.wgpu_options.wgpu_setup = wgpu_setup(software);
    }
    eframe::run_native(
        "SAM Scheduler",
        options,
        Box::new(move |cc| {
            started.set(true);
            crate::theme::install(&cc.egui_ctx);
            let mut app = crate::app::App::new(path.to_owned());
            let file = crate::schd_ui::request::take();
            crate::schd_ui::request::listen(cc.egui_ctx.clone());
            match compat.clone() {
                Some((source, user)) => app.open_dialog(crate::dialogs::Dialog::OpenCompatDatabase(Box::new(
                    crate::compat_database_ui::OpenCompatDatabase::from_source(path, source, user),
))),
                // SAM was started by a double click on a.schd.
                None if file.is_some() => app.open_schd(&file.unwrap_or_default()),
                None => app.open_welcome_at_startup(),
            }
            // How the run before ended, when it did not close normally: the strip offers to email us the log.
            crate::problem_report::offer_at_start(&mut app);
            if let Some(state) = &cc.wgpu_render_state {
                let info = state.adapter.get_info();
                startup_log(path, &format!(
                    "Started wgpu on {} ({:?}, {:?})", info.name, info.backend, info.device_type,
));
            } else if let Some(gl) = &cc.gl {
                let details = GLOW_ADAPTER_LOG.0.lock().ok().and_then(|mut details| details.take());
                startup_log(path, &details.map_or_else(
                    || format!("Started Glow (OpenGL {:?})", gl.version()),
                    |details| format!("Started Glow\n{details}"),
));
            }
            Ok(Box::new(app))
        }),
)
}

/// A small window before the main one, with the same
/// renderer choice as the main window: SAM_RENDERER, else Glow and then wgpu when Glow cannot start.
pub(crate) fn launch_small(
    title: &str,
    size: [f32; 2],
    make: &mut dyn FnMut(&eframe::CreationContext<'_>) -> Box<dyn eframe::App>,
) -> eframe::Result {
    use eframe::Error::{Glutin, NoGlutinConfigs, OpenGL};
    let started = Cell::new(false);
    let mut attempt = |renderer: Renderer, software: bool| {
        let mut options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
.with_inner_size(size)
.with_min_inner_size([520., 420.])
.with_icon(Arc::new(window_icon())),
            centered: true,
            window_builder: Some(Box::new(crate::window_memory::on_screen)),
            renderer,
            run_and_return: true,
..Default::default()
        };
        if renderer == Renderer::Wgpu {
            options.wgpu_options.wgpu_setup = wgpu_setup(software);
        }
        let started = &started;
        let make = &mut *make;
        eframe::run_native(
            title,
            options,
            Box::new(move |cc| {
                started.set(true);
                crate::theme::install(&cc.egui_ctx);
                Ok(make(cc))
            }),
)
    };
    match std::env::var("SAM_RENDERER").as_deref() {
        Ok("glow") => attempt(Renderer::Glow, false),
        Ok("wgpu") => attempt(Renderer::Wgpu, false),
        Ok("software") => attempt(Renderer::Wgpu, true),
        _ => match attempt(Renderer::Glow, false) {
            Err(Glutin(_) | NoGlutinConfigs(..) | OpenGL(_)) if !started.get() => attempt(Renderer::Wgpu, false),
            result => result,
        },
    }
}

/// The drawing libraries' own messages: the graphics card's name, and their warnings and errors for SAM's log.
fn watch_log() {
    if log::set_logger(&GLOW_ADAPTER_LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
}

// egui_glow reads the driver strings while its context is current.
static GLOW_ADAPTER_LOG: GlowAdapterLog = GlowAdapterLog(Mutex::new(None));

struct GlowAdapterLog(Mutex<Option<String>>);

impl log::Log for GlowAdapterLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn || metadata.target() == "egui_glow::painter" && metadata.level() == log::Level::Debug
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let message = record.args().to_string();
            if record.level() <= log::Level::Warn {
                sam_storage::run_log::line(&format!("{} from {}: {}", record.level(), record.target(), sam_domain::problem_report::without_names(&message, [])));
            }
            if message.contains("opengl renderer:")
                && let Ok(mut details) = self.0.lock()
            {
                *details = Some(message.trim().to_owned());
            }
        }
    }

    fn flush(&self) {}
}

pub fn wgpu_setup(software: bool) -> WgpuSetup {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    if cfg!(windows) {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
    }
    if software {
        setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            adapters.iter()
.find(|adapter| {
                    adapter.get_info().device_type == wgpu::DeviceType::Cpu
                        && surface.is_none_or(|surface| adapter.is_surface_supported(surface))
                })
.cloned()
.ok_or_else(|| "No compatible wgpu software adapter found".to_owned())
        }));
    }
    WgpuSetup::CreateNew(setup)
}

fn startup_log(path: &Path, message: &str) {
    eprintln!("{message}");
    sam_storage::run_log::line(message);
    if let Ok(mut log) = std::fs::OpenOptions::new()
.create(true)
.append(true)
.open(path.with_extension("startup.log"))
    {
        let _ = writeln!(log, "{message}");
    }
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn window_icon_is_the_64_px_mark() {
        let icon = super::window_icon();
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        // The tile is Sam blue at its centre-left edge and see-through in the corners.
        let px = |x: usize, y: usize| &icon.rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(px(0, 0)[3], 0);
        assert!(px(4, 32)[3] > 200 && px(4, 32)[2] > px(4, 32)[0], "{:?}", px(4, 32));
    }
}
