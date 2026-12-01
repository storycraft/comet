//! Every component of `comet-components` in a window.

use comet::reactive_graph::signal::{ReadSignal, RwSignal};
use comet::{prelude::*, winit::window::WindowAttributes};
use comet_components::{prelude::*, svg::SvgSource};
use comet_geometry::{AutoValue, Point};
use comet_paint::style::Paint;
use peniko::Color;
use taffy::{AlignItems, FlexDirection, FlexWrap, Overflow};

const BACKGROUND: Color = Color::from_rgb8(239, 242, 247);
const FERRIS: &[u8] = include_bytes!("../assets/ferris.svg");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    comet::run(
        WindowAttributes::default().with_title("comet components"),
        app,
    )
}

fn app(cx: &UiCx) {
    let cx = &cx.within(
        cx.div()
            .size(size(vw(100), vh(100)))
            .overflow(Point::new(Overflow::Scroll, Overflow::Scroll))
            .append(),
    );
    let cx = &cx.within(
        cx.div()
            .role(Role::Main)
            .background(Paint::Solid(BACKGROUND))
            .color(AutoValue::Value(Paint::Solid(Color::from_rgb8(36, 46, 63))))
            .font_size(px(15))
            .padding(all(px(24)))
            .min_size(size(auto(), vh(100)))
            .append(),
    );
    heading(cx, 1).text("Comet components").build(|node| node);
    let cx = &cx.within(
        cx.div()
            .flex()
            .flex_wrap(FlexWrap::Wrap)
            .gap(size(px(16), px(16)))
            .margin(sides(px(16), px(0), px(0), px(0)))
            .append(),
    );
    texts(cx);
    buttons(cx);
    toggles(cx);
    fields(cx);
    feedback(cx);
    media(cx);
    scrolling(cx);
    flow(cx);
}

/// A white card titled `title`, in a column, returning a context to build
/// its body with, below the title.
fn card(cx: &UiCx, title: &str) -> UiCx {
    let cx = cx.within(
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
            .append(),
    );
    heading(&cx, 4).text(title.to_owned()).build(|node| node);
    cx
}

fn row(cx: &UiCx) -> NodeBuild<'_> {
    cx.div()
        .flex()
        .flex_wrap(FlexWrap::Wrap)
        .align_items(AlignItems::CENTER)
        .gap(size(px(12), px(12)))
}

fn texts(cx: &UiCx) {
    let cx = &card(cx, "Text");
    heading(cx, 2).text("Heading 2").build(|node| node);
    label(cx).text("A label").build(|node| node);
    caption(cx).text("A muted caption").build(|node| node);
    let cx = &cx.within(cx.div().append());
    cx.text("Paragraph with ").append();
    strong(cx).text("strong").build(|node| node);
    cx.text(", ").append();
    emphasis(cx).text("emphasis").build(|node| node);
    cx.text(", ").append();
    code(cx).text("code()").build(|node| node);
    cx.text(" and a ").append();
    link(cx)
        .text("link")
        .on_click(Handler::new(|_, _| println!("link clicked")))
        .build(|node| node);
    cx.text(".").append();
}

fn buttons(cx: &UiCx) {
    let (count, set_count) = signal(0);

    let cx = &card(cx, "Buttons");
    {
        let cx = &cx.within(row(cx).append());
        button(cx)
            .label("Count up")
            .on_click(Handler::new(move |_, _| {
                set_count.update(|count| *count += 1)
            }))
            .build(|node| node);
        button(cx)
            .label("Disabled")
            .disabled(true)
            .build(|node| node);
        // Styled after the component: a pill.
        button(cx)
            .label("Custom")
            .build(|node| node.border_radius(all(px(999))));
    }

    cx.text_with(move || format!("Clicked {} times", count.get()))
        .append();
}

fn toggles(cx: &UiCx) {
    let checked = RwSignal::new(true);
    let on = RwSignal::new(false);

    let cx = &card(cx, "Toggles");
    checkbox(cx)
        .checked(checked)
        .label("Checked checkbox")
        .build(|node| node);
    checkbox(cx).label("Unchecked").build(|node| node);
    switch(cx)
        .checked(on)
        .label(Signal::derive(move || {
            if on.get() { "Switch on" } else { "Switch off" }.to_owned()
        }))
        .build(|node| node);
}

fn fields(cx: &UiCx) {
    let text = RwSignal::new("Hello".to_owned());
    let volume = RwSignal::new(0.4);
    let fruit = RwSignal::new(Some("pear"));

    let cx = &card(cx, "Fields");
    text_field(cx)
        .value(text)
        .placeholder("Type something")
        .on_submit(Handler::new(|_, text: &String| {
            println!("submitted {text}")
        }))
        .build(|node| node);
    text_field(cx).placeholder("Empty field").build(|node| node);
    cx.text_with(move || format!("Text: {}", text.get()))
        .append();
    {
        let cx = &cx.within(row(cx).append());
        slider(cx)
            .value(volume)
            .step(0.05)
            .build(|node| node.size(size(px(200), px(20))));
        cx.text_with(move || format!("{:.2}", volume.get()))
            .append();
    }

    select(cx)
        .value(fruit)
        .options(vec![
            SelectOption::new("apple", "Apple"),
            SelectOption::new("pear", "Pear"),
            SelectOption::new("plum", "Plum"),
        ])
        .placeholder("Pick a fruit")
        .build(|node| node);
}

fn feedback(cx: &UiCx) {
    let (progress, set_progress) = signal(0.0);

    let cx = &card(cx, "Feedback");
    let bar = progress_bar(cx)
        .value(progress)
        .build(|node| node.size(size(px(240), px(8))));
    animate(cx, bar, move |delta| {
        set_progress.update(|value| *value = (*value + delta.as_secs_f64() * 0.2).fract())
    });
    progress_bar(cx).build(|node| node.size(size(px(240), px(8))));
    let cx = &cx.within(row(cx).append());
    spinner(cx).build(|node| node);
    spinner(cx).build(|node| node.size(size(px(40), px(40))));
}

fn media(cx: &UiCx) {
    let ferris = SvgSource::parse(FERRIS).expect("the sample SVG parses");

    let cx = &card(cx, "Media");
    svg(cx)
        .source(ferris)
        .build(|node| node.size(size(px(160), auto())));
}

fn scrolling(cx: &UiCx) {
    let cx = &card(cx, "Scroll area");
    scroll_area(cx)
        .content(|cx| {
            for index in 1..=30 {
                let cx = &cx.within(cx.div().append());
                cx.text(format!("Row {index}")).append();
            }
        })
        .build(|node| {
            node.size(size(px(240), px(140)))
                .border(all(px(1)))
                .border_fill(Paint::Solid(Color::from_rgb8(206, 214, 230)))
                .border_radius(all(px(8)))
                .padding(all(px(8)))
        });
}

fn flow(cx: &UiCx) {
    let shown = RwSignal::new(true);
    let items = RwSignal::new(vec![1, 2, 3]);
    let tab = RwSignal::new(0usize);

    let cx = &card(cx, "Control flow");
    // Built once, kept detached while not shown.
    let tabs = [
        cx.text("First tab content").build(),
        cx.text("Second tab content").build(),
    ];

    {
        let cx = &cx.within(row(cx).append());
        button(cx)
            .label("Toggle")
            .on_click(Handler::new(move |_, _| {
                shown.update(|shown| *shown = !*shown)
            }))
            .build(|node| node);
        button(cx)
            .label("Add")
            .on_click(Handler::new(move |_, _| {
                items.update(|items| items.push(items.len() as i32 + 1))
            }))
            .build(|node| node);
        button(cx)
            .label("Reverse")
            .on_click(Handler::new(move |_, _| {
                items.update(|items| items.reverse())
            }))
            .build(|node| node);
        button(cx)
            .label("Switch tab")
            .on_click(Handler::new(move |_, _| tab.update(|tab| *tab = 1 - *tab)))
            .build(|node| node);
    }

    {
        let built = cx.div();
        let built_key = built.append();
        let cx = &cx.within(built_key);
        show(cx)
            .when(shown)
            .children(|cx: &UiCx| cx.text("Shown while toggled on").append())
            .fallback(|cx: &UiCx| cx.text("Hidden: fallback").append())
            .build();
        built_key
    };
    {
        let cx = &cx.within(cx.div().flex().gap(size(px(8), px(8))).append());
        index(cx)
            .each(items)
            .children(|cx: &UiCx, item: i32, position: ReadSignal<usize>| {
                let cx = &cx.within(
                    cx.div()
                        .padding(axis(px(4), px(8)))
                        .border_radius(all(px(6)))
                        .background(Paint::Solid(Color::from_rgb8(224, 233, 255)))
                        .append(),
                );
                cx.text_with(move || format!("#{item} @{}", position.get()))
                    .append();
            })
            .build();
    }

    let cx = &cx.within(cx.div().append());
    dynamic(cx)
        .node(Signal::derive(move || Some(tabs[tab.get()])))
        .build();
}
