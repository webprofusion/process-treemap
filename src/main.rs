#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("process-treemap reads processes through Windows APIs and only runs there");

mod layout;
mod process;
mod tree;
mod ui;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowAppearance, WindowBounds, WindowOptions, px,
    size,
};

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.set_window_appearance(Some(WindowAppearance::Dark));
        let bounds = Bounds::centered(None, size(px(1240.), px(800.)), cx);
        let options = WindowOptions {
            app_id: Some("process-treemap".into()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Process Treemap".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.spawn(async move |cx| {
            let opening = cx.update(|cx| {
                cx.open_window(options, |window, cx| {
                    cx.new(|cx| ui::ProcessMap::new(window, cx))
                })
            });
            if let Err(err) = opening.await {
                eprintln!("Could not open the window: {err}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
