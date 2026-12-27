use crate::{
    layout::{self, Rect, Tile},
    process::{self, Process, Snapshot},
    tree::{self, Baseline, Grouping, Key, Metric, Node},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    SharedString, Stateful, Window, container_query, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::Duration,
};

const REFRESH: Duration = Duration::from_secs(2);

const PAGE: u32 = 0x0b0b0b;
const SURFACE: u32 = 0x191919;
const RAISED: u32 = 0x303030;
const TEXT: u32 = 0xefefef;
const MUTED: u32 = 0x9c9c9c;
const ON_TILE: u32 = 0xffffff;
const ERROR: u32 = 0xeb6263;
/// One background per nesting level, so that groups inside groups stay distinct.
const GROUPS: [u32; 3] = [0x262626, 0x303030, 0x3a3a3a];

/// Sequential blue for size. White text stays readable at both ends.
const SMALL: u32 = 0x0e3d7e;
const LARGE: u32 = 0x2370cd;
/// Blue and red around a neutral grey for change.
const SHRUNK: u32 = 0x2370cd;
const STEADY: u32 = 0x383838;
const GROWN: u32 = 0xdc3c3d;

const MB: f64 = 1024. * 1024.;
const CPU_PERCENT: f64 = process::ALL_CPU as f64 / 100.;

/// What the colours mean for one measure.
struct Scale {
    /// Sizes at the two ends of the size colours. Fixed, so that a process keeps
    /// its colour when others come and go.
    size: (f64, f64),
    size_legend: (&'static str, &'static str),
    /// Change that reaches full colour.
    change: f64,
    change_legend: (&'static str, &'static str),
}

const MEMORY_SCALE: Scale = Scale {
    size: (8. * MB, 2048. * MB),
    size_legend: ("8 MB or less", "2 GB or more"),
    change: 256. * MB,
    change_legend: ("−256 MB", "+256 MB since baseline"),
};
const CPU_SCALE: Scale = Scale {
    size: (0.1 * CPU_PERCENT, 25. * CPU_PERCENT),
    size_legend: ("0.1% or less", "25% or more"),
    change: 10. * CPU_PERCENT,
    change_legend: ("−10%", "+10% since baseline"),
};

fn scale(metric: Metric) -> &'static Scale {
    match metric {
        Metric::WorkingSet | Metric::Commit => &MEMORY_SCALE,
        Metric::Cpu => &CPU_SCALE,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorBy {
    Size,
    Change,
}

pub struct ProcessMap {
    processors: u32,
    snapshot: Snapshot,
    baseline: Baseline,
    error: Option<String>,
    grouping: Grouping,
    metric: Metric,
    color_by: ColorBy,
    paused: bool,
    filter: String,
    /// Groups opened from the root down to the one on screen.
    zoom: Vec<Key>,
    root: Rc<Node>,
    focus: FocusHandle,
}

impl ProcessMap {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.spawn(async move |this, cx| {
            loop {
                let paused = this.read_with(cx, |this, _| this.paused);
                let Ok(paused) = paused else { break };
                if !paused {
                    let result = cx.background_spawn(async { process::snapshot() }).await;
                    let updated = this.update(cx, |this, cx| {
                        // Pausing while a reading was in progress discards it.
                        if !this.paused {
                            this.receive(result);
                            cx.notify();
                        }
                    });
                    if updated.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(REFRESH).await;
            }
        })
        .detach();
        let mut this = ProcessMap {
            processors: process::processors(),
            snapshot: Snapshot::default(),
            baseline: Baseline::new(),
            error: None,
            grouping: Grouping::Name,
            metric: Metric::WorkingSet,
            color_by: ColorBy::Size,
            paused: false,
            filter: String::new(),
            zoom: Vec::new(),
            root: Rc::new(tree::build(
                &[],
                Grouping::Flat,
                Metric::WorkingSet,
                &Baseline::new(),
                "",
            )),
            focus,
        };
        this.rebuild();
        this
    }

    fn receive(&mut self, result: std::io::Result<Snapshot>) {
        match result {
            Ok(mut snapshot) => {
                // CPU use takes two readings, so the second replaces the first baseline.
                let starting = self.snapshot.system.cpu.is_none();
                snapshot.measure_cpu(&self.snapshot, self.processors);
                self.snapshot = snapshot;
                self.error = None;
                if starting {
                    self.reset_baseline();
                }
                self.rebuild();
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    fn reset_baseline(&mut self) {
        let processes = self.snapshot.processes.iter();
        self.baseline = processes.map(|p| (p.id, p.clone())).collect();
    }

    fn rebuild(&mut self) {
        self.root = Rc::new(tree::build(
            &self.snapshot.processes,
            self.grouping,
            self.metric,
            &self.baseline,
            &self.filter,
        ));
        // Leave any group that no longer exists.
        let depth = self.zoomed().len() - 1;
        self.zoom.truncate(depth);
    }

    /// The nodes from the root to the group on screen.
    fn zoomed(&self) -> Vec<&Node> {
        let mut path = vec![&*self.root];
        for key in &self.zoom {
            match path[path.len() - 1].child(key) {
                Some(node) if !node.children.is_empty() => path.push(node),
                _ => break,
            }
        }
        path
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        match key.key.as_str() {
            "escape" => {
                if self.filter.is_empty() {
                    self.zoom.pop();
                } else {
                    self.filter.clear();
                }
            }
            "backspace" => {
                if self.filter.pop().is_none() {
                    self.zoom.pop();
                }
            }
            _ => match &key.key_char {
                Some(text) if !text.chars().any(char::is_control) => self.filter.push_str(text),
                _ => return,
            },
        }
        self.rebuild();
        cx.stop_propagation();
        cx.notify();
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let choice = |id: &'static str, text: &'static str, active: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(3.))
                .rounded_sm()
                .cursor_pointer()
                .text_color(rgb(if active { TEXT } else { MUTED }))
                .when(active, |s| s.bg(rgb(0x474747)))
                .when(!active, |s| s.hover(|s| s.text_color(rgb(TEXT))))
                .child(text)
        };
        let set = |name: &'static str, choices: Vec<Stateful<Div>>| {
            row()
                .gap_2()
                .child(div().text_color(rgb(MUTED)).child(name))
                .child(
                    row()
                        .p(px(2.))
                        .rounded_md()
                        .bg(rgb(RAISED))
                        .children(choices),
                )
        };
        let groupings = [
            ("by-name", "Name", Grouping::Name),
            ("by-parent", "Process tree", Grouping::Parent),
            ("flat", "None", Grouping::Flat),
        ]
        .map(|(id, text, value)| {
            choice(id, text, self.grouping == value).on_click(cx.listener(move |this, _, _, cx| {
                this.grouping = value;
                this.zoom.clear();
                this.rebuild();
                cx.notify();
            }))
        });
        let metrics = [
            ("working-set", "RAM", Metric::WorkingSet),
            ("commit", "Committed", Metric::Commit),
            ("cpu", "CPU", Metric::Cpu),
        ]
        .map(|(id, text, value)| {
            choice(id, text, self.metric == value).on_click(cx.listener(move |this, _, _, cx| {
                this.metric = value;
                this.rebuild();
                cx.notify();
            }))
        });
        let colors = [
            ("color-size", "Size", ColorBy::Size),
            ("color-change", "Change", ColorBy::Change),
        ]
        .map(|(id, text, value)| {
            choice(id, text, self.color_by == value).on_click(cx.listener(move |this, _, _, cx| {
                this.color_by = value;
                cx.notify();
            }))
        });
        let filter = if self.filter.is_empty() {
            div()
                .text_color(rgb(MUTED))
                .child("Type a name or PID to filter")
                .into_any_element()
        } else {
            button("clear-filter", format!("Filter: {}  ✕", self.filter))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.filter.clear();
                    this.rebuild();
                    cx.notify();
                }))
                .into_any_element()
        };
        row()
            .flex_wrap()
            .gap_x_4()
            .gap_y_2()
            .child(set("Group", groupings.into()))
            .child(set("Show", metrics.into()))
            .child(set("Colour", colors.into()))
            .child(
                button("pause", if self.paused { "Resume" } else { "Pause" }).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.paused = !this.paused;
                        cx.notify();
                    }),
                ),
            )
            .when(self.color_by == ColorBy::Change, |s| {
                s.child(button("baseline", "Reset baseline").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.reset_baseline();
                        this.rebuild();
                        cx.notify();
                    },
                )))
            })
            .child(filter)
    }

    fn heading(&self, path: &[&Node], cx: &mut Context<Self>) -> Div {
        let last = path.len() - 1;
        let crumbs = path.iter().enumerate().flat_map(|(i, node)| {
            let crumb = div()
                .id(("crumb", i))
                .truncate()
                .text_color(rgb(if i == last { TEXT } else { MUTED }))
                .child(node.label.clone())
                .when(i < last, |s| {
                    s.cursor_pointer()
                        .hover(|s| s.text_color(rgb(TEXT)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.zoom.truncate(i);
                            cx.notify();
                        }))
                });
            let separator =
                (i > 0).then(|| div().text_color(rgb(MUTED)).child("›").into_any_element());
            separator.into_iter().chain([crumb.into_any_element()])
        });
        let current = path[last];
        let system = &self.snapshot.system;
        let of = |used, total| format!("{} of {}", bytes(used), bytes(total));
        let (what, used) = match self.metric {
            Metric::WorkingSet => ("RAM", of(system.physical_used, system.physical_total)),
            Metric::Commit => ("Commit", of(system.commit_used, system.commit_limit)),
            Metric::Cpu => ("CPU", system.cpu.map_or("measuring…".into(), percent)),
        };
        row()
            .justify_between()
            .gap_4()
            .child(
                row()
                    .min_w_0()
                    .gap_2()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(crumbs)
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgb(MUTED))
                            .child(format!(
                                "{} in {}",
                                amount(self.metric, current.value),
                                processes(current.count)
                            )),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(MUTED))
                    .child(format!("{what} in use, whole system: {used}")),
            )
    }

    fn footer(&self) -> Div {
        let scale = scale(self.metric);
        let (from, to, (low, high)) = match self.color_by {
            ColorBy::Size => (SMALL, LARGE, scale.size_legend),
            ColorBy::Change => (SHRUNK, GROWN, scale.change_legend),
        };
        let bar = |from, to| {
            div().h(px(10.)).w(px(70.)).bg(linear_gradient(
                90.,
                linear_color_stop(rgb(from), 0.),
                linear_color_stop(rgb(to), 1.),
            ))
        };
        let scale = match self.color_by {
            ColorBy::Size => row().child(bar(from, to)),
            ColorBy::Change => row().child(bar(from, STEADY)).child(bar(STEADY, to)),
        };
        let legend = row().gap_2().child(low).child(scale).child(high);
        let status = match &self.error {
            Some(err) => div()
                .text_color(rgb(ERROR))
                .child(format!("Could not read processes: {err}")),
            None if self.paused => div().text_color(rgb(TEXT)).child("Paused"),
            None => div().child("Click a group to open it. Esc or right-click goes back."),
        };
        row()
            .justify_between()
            .gap_4()
            .text_size(px(12.))
            .text_color(rgb(MUTED))
            .child(legend)
            .child(status)
    }
}

impl Render for ProcessMap {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.zoomed();
        let view = cx.entity();
        let root = self.root.clone();
        let zoom = self.zoom.clone();
        let (metric, color_by) = (self.metric, self.color_by);
        let current = path[path.len() - 1];
        let empty = (current.value == 0).then(|| {
            let message = if self.snapshot.processes.is_empty() {
                "Reading processes…".to_string()
            } else if current.children.is_empty() {
                format!("No process matches “{}”", self.filter)
            } else if metric != Metric::Cpu {
                "No memory in use here".to_string()
            } else if self.snapshot.system.cpu.is_none() {
                "Measuring CPU use…".to_string()
            } else {
                "No CPU in use here".to_string()
            };
            row()
                .size_full()
                .justify_center()
                .text_color(rgb(MUTED))
                .child(message)
        });
        let map = container_query(move |size, _, _| {
            let area = Rect {
                x: 0.,
                y: 0.,
                w: size.width.into(),
                h: size.height.into(),
            };
            let current = zoom
                .iter()
                .try_fold(&*root, |node, key| node.child(key))
                .unwrap_or(&root);
            div().relative().size_full().overflow_hidden().children(
                layout::tiles(current, area)
                    .iter()
                    .map(|tile| draw_tile(tile, metric, color_by, &view)),
            )
        });
        div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.zoom.pop();
                    cx.notify();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .bg(rgb(PAGE))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .font_family("Segoe UI")
            .child(self.heading(&path, cx))
            .child(self.toolbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(rgb(PAGE))
                    .child(match empty {
                        Some(message) => message.into_any_element(),
                        None => map.into_any_element(),
                    }),
            )
            .child(self.footer())
    }
}

fn draw_tile(
    tile: &Tile,
    metric: Metric,
    color_by: ColorBy,
    view: &Entity<ProcessMap>,
) -> AnyElement {
    let Rect { x, y, w, h } = tile.rect;
    let node = tile.node;
    let mut hasher = DefaultHasher::new();
    node.key.hash(&mut hasher);
    let id = ("tile", hasher.finish());

    // A gap of 2px between neighbours, less where it would swallow the tile.
    let gap = if w.min(h) > 6. { 1. } else { 0.25 };
    let frame = div()
        .absolute()
        .left(px(x + gap))
        .top(px(y + gap))
        .w(px(w - gap * 2.))
        .h(px(h - gap * 2.))
        .overflow_hidden()
        .rounded(px(if w.min(h) > 24. { 3. } else { 0. }));

    let details = node.clone();
    let group = tile.group.cloned();
    let view = view.clone();
    // Open groups respond through their header. Their contents cover the rest.
    let interactive = move |s: Stateful<Div>| {
        s.tooltip(move |_, cx| {
            let command_line = details
                .process
                .as_ref()
                .and_then(|p| process::command_line(p.id.pid));
            let node = details.clone();
            cx.new(|_| Details {
                node,
                metric,
                command_line,
            })
            .into()
        })
        .tooltip_show_delay(Duration::from_millis(150))
        .when_some(group, |s, group| {
            s.cursor_pointer().on_click(move |_, _, cx: &mut App| {
                view.update(cx, |this, cx| {
                    this.zoom.push(group.clone());
                    cx.notify();
                })
            })
        })
    };

    if tile.open {
        let color = GROUPS[tile.depth % GROUPS.len()];
        let header = row()
            .id(id)
            .w_full()
            .h(px(layout::HEADER - 1.))
            .px(px(5.))
            .gap_2()
            .text_size(px(12.))
            .hover(|s| s.bg(rgb(0x474747)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(node.label.clone()),
            )
            .when(w > 130., |s| {
                s.child(
                    div()
                        .flex_none()
                        .text_color(rgb(0xc2c2c2))
                        .child(amount(metric, node.value)),
                )
            });
        return frame
            .bg(rgb(color))
            .child(interactive(header))
            .into_any_element();
    }

    let color = match color_by {
        ColorBy::Size => size_color(metric, node.value),
        ColorBy::Change => change_color(metric, node.delta),
    };
    let value = match color_by {
        ColorBy::Size => amount(metric, node.value),
        ColorBy::Change => change(metric, node.delta),
    };
    let tile = frame
        .id(id)
        .bg(rgb(color))
        .hover(|s| s.border_1().border_color(rgb(ON_TILE)))
        .text_color(rgb(ON_TILE))
        .text_size(px(12.))
        .line_height(px(17.))
        .when(w >= 36. && h >= 21., |s| {
            s.px(px(4.))
                .py(px(2.))
                .child(div().truncate().child(node.label.clone()))
                .when(h >= 40., |s| s.child(div().truncate().child(value)))
        });
    interactive(tile).into_any_element()
}

/// The tooltip for a process or group.
struct Details {
    node: Node,
    metric: Metric,
    command_line: Option<String>,
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = |name: &'static str, value: String| {
            row()
                .justify_between()
                .gap_4()
                .child(div().text_color(rgb(MUTED)).child(name))
                .child(value)
        };
        let node = &self.node;
        let changed = match self.metric {
            Metric::WorkingSet => "RAM since baseline",
            Metric::Commit => "Committed since baseline",
            Metric::Cpu => "CPU since baseline",
        };
        let body = match &node.process {
            Some(Process {
                id,
                private_working_set,
                commit,
                cpu,
                threads,
                handles,
                ..
            }) => vec![
                line("PID", id.pid.to_string()),
                line("In RAM", bytes(*private_working_set)),
                line("Committed", bytes(*commit)),
                line("CPU", percent(*cpu)),
                line(changed, change(self.metric, node.delta)),
                line("Threads", threads.to_string()),
                line("Handles", handles.to_string()),
            ],
            None => vec![
                line("Total", amount(self.metric, node.value)),
                line("Processes", node.count.to_string()),
                line(changed, change(self.metric, node.delta)),
            ],
        };
        let title = node.process.as_ref().map_or(&node.label, |p| &p.name);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(420.))
            .m_2()
            .p(px(10.))
            .rounded_md()
            .border_1()
            .border_color(rgb(0x474747))
            .bg(rgb(SURFACE))
            .font_family("Segoe UI")
            .text_size(px(12.))
            .text_color(rgb(TEXT))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.))
                    .child(title.clone()),
            )
            .children(body)
            .children(self.command_line.as_ref().map(|text| {
                div()
                    .w_full()
                    .pt_1()
                    .line_clamp(4)
                    .text_color(rgb(MUTED))
                    .child(text.clone())
            }))
    }
}

fn row() -> Div {
    div().flex().items_center()
}

fn button(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py(px(5.))
        .rounded_md()
        .cursor_pointer()
        .bg(rgb(RAISED))
        .hover(|s| s.bg(rgb(0x474747)))
        .child(text.into())
}

fn processes(count: usize) -> String {
    format!("{count} process{}", if count == 1 { "" } else { "es" })
}

/// Binary units with the names that Windows uses.
fn bytes(value: u64) -> String {
    let mb = value as f64 / MB;
    if mb >= 1023.5 {
        format!("{:.2} GB", mb / 1024.)
    } else if mb >= 10. {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

fn percent(cpu: u64) -> String {
    format!("{:.1}%", cpu as f64 / CPU_PERCENT)
}

fn amount(metric: Metric, value: u64) -> String {
    match metric {
        Metric::WorkingSet | Metric::Commit => bytes(value),
        Metric::Cpu => percent(value),
    }
}

fn change(metric: Metric, delta: i64) -> String {
    let size = amount(metric, delta.unsigned_abs());
    match delta {
        _ if size == amount(metric, 0) => "No change".into(),
        ..0 => format!("−{size}"),
        _ => format!("+{size}"),
    }
}

fn mix(from: u32, to: u32, t: f64) -> u32 {
    let channel = |shift: u32| {
        let (a, b) = ((from >> shift & 255) as f64, (to >> shift & 255) as f64);
        ((a + (b - a) * t.clamp(0., 1.)).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn size_color(metric: Metric, value: u64) -> u32 {
    let (min, max) = scale(metric).size;
    mix(
        SMALL,
        LARGE,
        (value as f64 / min).log2() / (max / min).log2(),
    )
}

fn change_color(metric: Metric, delta: i64) -> u32 {
    let end = if delta < 0 { SHRUNK } else { GROWN };
    // The square root brings out small leaks.
    let t = (delta.unsigned_abs() as f64 / scale(metric).change).sqrt();
    mix(STEADY, end, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        let mb = 1u64 << 20;
        assert_eq!(bytes(0), "0.0 MB");
        assert_eq!(bytes(mb * 3 / 2), "1.5 MB");
        assert_eq!(bytes(mb * 340), "340 MB");
        assert_eq!(bytes(mb * 1024), "1.00 GB");
        let ram = Metric::WorkingSet;
        assert_eq!(change(ram, -(mb as i64) * 20), "−20 MB");
        assert_eq!(change(ram, mb as i64 * 2), "+2.0 MB");
        assert_eq!(change(ram, -100), "No change");
        assert_eq!(amount(Metric::Cpu, 62_500), "6.2%");
        assert_eq!(change(Metric::Cpu, -31_000), "−3.1%");
        assert_eq!(change(Metric::Cpu, 400), "No change");
    }

    #[test]
    fn colors_stop_at_the_ends_of_the_scale() {
        for metric in [Metric::WorkingSet, Metric::Commit, Metric::Cpu] {
            assert_eq!(size_color(metric, 0), SMALL);
            assert_eq!(size_color(metric, 1 << 40), LARGE);
            assert_eq!(change_color(metric, 0), STEADY);
            assert_eq!(change_color(metric, 1 << 40), GROWN);
            assert_eq!(change_color(metric, -(1 << 40)), SHRUNK);
        }
    }
}
