//! Every component of `comet-components` in a window.
//!
//! Run with `--png <path>` to render one frame into a PNG instead, with the
//! CPU renderer.

use std::{fs, io::BufWriter};

use anyrender::{AntiAliasing, ImageRenderer, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use comet::reactive_graph::signal::{ReadSignal, RwSignal};
use comet::{prelude::*, shell::window::Window, winit::dpi::PhysicalSize};
use comet_components::{prelude::*, svg::SvgSource};
use comet_geometry::{AutoValue, Point};
use comet_paint::style::Paint;
use comet_tree::node::NodeKey;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use kurbo::Affine;
use peniko::Color;
use taffy::{AlignItems, FlexDirection, FlexWrap, Overflow};

const BACKGROUND: Color = Color::from_rgb8(239, 242, 247);
const FERRIS: &[u8] = include_bytes!("common/images/ferris.svg");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("--png"), Some(path)) => render(&path),
        _ => comet::run(
            comet::winit::window::WindowAttributes::default().with_title("comet components"),
            app,
        ),
    }
}

/// Render a frame of the UI into the PNG at `path`.
fn render(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: u32 = 1000;
    const HEIGHT: u32 = 1100;

    let mut window = Window::new(app);
    window.resize(PhysicalSize::new(WIDTH, HEIGHT), 1.0);
    // Measured components lay out again once their boxes are known.
    for _ in 0..4 {
        window.poll();
        window.layout();
    }

    let mut renderer = VelloCpuImageRenderer::new(WIDTH, HEIGHT);
    let mut data = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    renderer.render(
        |scene| {
            scene.fill(
                peniko::Fill::NonZero,
                Affine::IDENTITY,
                BACKGROUND,
                None,
                &kurbo::Rect::new(0.0, 0.0, WIDTH as f64, HEIGHT as f64),
                AntiAliasing::Enabled,
            );
            window.paint(scene);
        },
        &mut data,
    );

    PngEncoder::new(BufWriter::new(fs::File::create(path)?)).write_image(
        &data,
        WIDTH,
        HEIGHT,
        ExtendedColorType::Rgba8,
    )?;
    Ok(())
}

fn app(cx: &UiCx) -> NodeKey {
    cx.div()
        .size(size(vw(100), vh(100)))
        .overflow(Point::new(Overflow::Scroll, Overflow::Scroll))
        .children(|cx| {
            cx.div()
                .role(Role::Main)
                .background(Paint::Solid(BACKGROUND))
                .color(AutoValue::Value(Paint::Solid(Color::from_rgb8(36, 46, 63))))
                .font_size(px(15))
                .padding(all(px(24)))
                .min_size(size(auto(), vh(100)))
                .children(|cx| {
                    let title = heading(cx, 1).text("Comet components").build(|node| node);
                    let sections = cx
                        .div()
                        .flex()
                        .flex_wrap(FlexWrap::Wrap)
                        .gap(size(px(16), px(16)))
                        .margin(sides(px(16), px(0), px(0), px(0)))
                        .children(|cx| {
                            [
                                texts(cx),
                                buttons(cx),
                                toggles(cx),
                                fields(cx),
                                feedback(cx),
                                media(cx),
                                scrolling(cx),
                                flow(cx),
                            ]
                        });
                    [title, sections]
                })
        })
}

/// A white card titled `title` holding `body`, in a column.
fn card<V: IntoView>(cx: &UiCx, title: &str, body: impl FnOnce(&UiCx) -> V) -> NodeKey {
    cx.div()
        .role(Role::Section)
        .background(Paint::Solid(Color::WHITE))
        .border_radius(all(px(12)))
        .padding(all(px(16)))
        .flex_basis(AutoValue::from(px(400.0)))
        .flex_grow(1.0)
        .min_size(size(px(0), auto()))
        .flex()
        .flex_direction(FlexDirection::Column)
        .align_items(AlignItems::START)
        .gap(size(px(12), px(12)))
        .children(|cx| {
            let title = heading(cx, 4).text(title.to_owned()).build(|node| node);
            std::iter::once(title).chain(body(cx))
        })
}

fn row<V: IntoView>(cx: &UiCx, children: impl FnOnce(&UiCx) -> V) -> NodeKey {
    cx.div()
        .flex()
        .flex_wrap(FlexWrap::Wrap)
        .align_items(AlignItems::CENTER)
        .gap(size(px(12), px(12)))
        .children(children)
}

fn texts(cx: &UiCx) -> NodeKey {
    card(cx, "Text", |cx| {
        [
            heading(cx, 2).text("Heading 2").build(|node| node),
            label(cx).text("A label").build(|node| node),
            caption(cx).text("A muted caption").build(|node| node),
            cx.div().children(|cx| {
                [
                    cx.text("Paragraph with ").build(),
                    strong(cx).text("strong").build(|node| node),
                    cx.text(", ").build(),
                    emphasis(cx).text("emphasis").build(|node| node),
                    cx.text(", ").build(),
                    code(cx).text("code()").build(|node| node),
                    cx.text(" and a ").build(),
                    link(cx)
                        .text("link")
                        .on_click(Handler::new(|_, _| println!("link clicked")))
                        .build(|node| node),
                    cx.text(".").build(),
                ]
            }),
        ]
    })
}

fn buttons(cx: &UiCx) -> NodeKey {
    let (count, set_count) = signal(0);

    card(cx, "Buttons", move |cx| {
        [
            row(cx, move |cx| {
                [
                    button(cx)
                        .label("Count up")
                        .on_click(Handler::new(move |_, _| {
                            set_count.update(|count| *count += 1)
                        }))
                        .build(|node| node),
                    button(cx)
                        .label("Disabled")
                        .disabled(true)
                        .build(|node| node),
                    // Styled after the component: a pill.
                    button(cx)
                        .label("Custom")
                        .build(|node| node.border_radius(all(px(999)))),
                ]
            }),
            cx.text_with(move || format!("Clicked {} times", count.get()))
                .build(),
        ]
    })
}

fn toggles(cx: &UiCx) -> NodeKey {
    let checked = RwSignal::new(true);
    let on = RwSignal::new(false);

    card(cx, "Toggles", move |cx| {
        [
            checkbox(cx)
                .checked(checked)
                .label("Checked checkbox")
                .build(|node| node),
            checkbox(cx).label("Unchecked").build(|node| node),
            switch(cx)
                .checked(on)
                .label(Signal::derive(move || {
                    if on.get() { "Switch on" } else { "Switch off" }.to_owned()
                }))
                .build(|node| node),
        ]
    })
}

fn fields(cx: &UiCx) -> NodeKey {
    let text = RwSignal::new("Hello".to_owned());
    let volume = RwSignal::new(0.4);
    let fruit = RwSignal::new(Some("pear"));

    card(cx, "Fields", move |cx| {
        [
            text_field(cx)
                .value(text)
                .placeholder("Type something")
                .on_submit(Handler::new(|_, text: &String| {
                    println!("submitted {text}")
                }))
                .build(|node| node),
            text_field(cx).placeholder("Empty field").build(|node| node),
            cx.text_with(move || format!("Text: {}", text.get()))
                .build(),
            row(cx, move |cx| {
                [
                    slider(cx)
                        .value(volume)
                        .step(0.05)
                        .build(|node| node.size(size(px(200), px(20)))),
                    cx.text_with(move || format!("{:.2}", volume.get())).build(),
                ]
            }),
            select(cx)
                .value(fruit)
                .options(vec![
                    SelectOption::new("apple", "Apple"),
                    SelectOption::new("pear", "Pear"),
                    SelectOption::new("plum", "Plum"),
                ])
                .placeholder("Pick a fruit")
                .build(|node| node),
        ]
    })
}

fn feedback(cx: &UiCx) -> NodeKey {
    let (progress, set_progress) = signal(0.0);
    on_frame(move |_, frame| {
        set_progress.update(|value| *value = (*value + frame.delta.as_secs_f64() * 0.2).fract())
    });

    card(cx, "Feedback", move |cx| {
        [
            progress_bar(cx)
                .value(progress)
                .build(|node| node.size(size(px(240), px(8)))),
            progress_bar(cx).build(|node| node.size(size(px(240), px(8)))),
            row(cx, |cx| {
                [
                    spinner(cx).build(|node| node),
                    spinner(cx).build(|node| node.size(size(px(40), px(40)))),
                ]
            }),
        ]
    })
}

fn media(cx: &UiCx) -> NodeKey {
    let ferris = SvgSource::parse(FERRIS).expect("the sample SVG parses");

    card(cx, "Media", move |cx| {
        [svg(cx)
            .source(ferris)
            .build(|node| node.size(size(px(160), auto())))]
    })
}

fn scrolling(cx: &UiCx) -> NodeKey {
    card(cx, "Scroll area", |cx| {
        [scroll_area(cx)
            .content(|cx| {
                (1..=30)
                    .map(|index| {
                        cx.div()
                            .children(|cx| cx.text(format!("Row {index}")).build())
                    })
                    .collect::<Vec<_>>()
            })
            .build(|node| {
                node.size(size(px(240), px(140)))
                    .border(all(px(1)))
                    .border_fill(Paint::Solid(Color::from_rgb8(206, 214, 230)))
                    .border_radius(all(px(8)))
                    .padding(all(px(8)))
            })]
    })
}

fn flow(cx: &UiCx) -> NodeKey {
    let shown = RwSignal::new(true);
    let items = RwSignal::new(vec![1, 2, 3]);
    let tab = RwSignal::new(0usize);

    card(cx, "Control flow", move |cx| {
        // Built once, kept detached while not shown.
        let tabs = [
            cx.text("First tab content").build(),
            cx.text("Second tab content").build(),
        ];

        [
            row(cx, move |cx| {
                [
                    button(cx)
                        .label("Toggle")
                        .on_click(Handler::new(move |_, _| {
                            shown.update(|shown| *shown = !*shown)
                        }))
                        .build(|node| node),
                    button(cx)
                        .label("Add")
                        .on_click(Handler::new(move |_, _| {
                            items.update(|items| items.push(items.len() as i32 + 1))
                        }))
                        .build(|node| node),
                    button(cx)
                        .label("Reverse")
                        .on_click(Handler::new(move |_, _| {
                            items.update(|items| items.reverse())
                        }))
                        .build(|node| node),
                    button(cx)
                        .label("Switch tab")
                        .on_click(Handler::new(move |_, _| tab.update(|tab| *tab = 1 - *tab)))
                        .build(|node| node),
                ]
            }),
            cx.div().children(move |cx| {
                show(cx)
                    .when(shown)
                    .children(|cx: &UiCx| cx.text("Shown while toggled on").build())
                    .fallback(|cx: &UiCx| cx.text("Hidden: fallback").build())
                    .build()
            }),
            cx.div().flex().gap(size(px(8), px(8))).children(move |cx| {
                index(cx)
                    .each(items)
                    .children(|cx: &UiCx, item: i32, position: ReadSignal<usize>| {
                        cx.div()
                            .padding(axis(px(4), px(8)))
                            .border_radius(all(px(6)))
                            .background(Paint::Solid(Color::from_rgb8(224, 233, 255)))
                            .children(move |cx| {
                                cx.text_with(move || format!("#{item} @{}", position.get()))
                                    .build()
                            })
                    })
                    .build()
            }),
            cx.div().children(move |cx| {
                dynamic(cx)
                    .node(Signal::derive(move || Some(tabs[tab.get()])))
                    .build()
            }),
        ]
    })
}
