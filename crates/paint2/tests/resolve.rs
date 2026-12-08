mod common;

use anyrender::filters::FilterEffect;
use comet_geom::Point as LayoutPoint;
use comet_layout::fragment::FragmentRef;
use comet_paint2::{
    buffer::PaintChunkType,
    style::{Filter, Layer, MixBlend, Opacity, ScrollLeft, ScrollTop, Transform},
};
use comet_prelayout::style::bx;
use comet_prepaint::shape::BoxShape;
use comet_tree::{node::Node, ui::Ui};
use kurbo::{Affine, Rect, Shape, Vec2};
use peniko::{BlendMode, Mix};
use taffy::Overflow;

use common::*;

#[test]
fn only_boxes_setting_chunk_styles_open_fragment_chunks() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let plain = ui.create(Node::Box, (fixed(10.0, 10.0),));
    let styled = [
        ui.create(Node::Box, (fixed(10.0, 10.0), Opacity(1.0))),
        ui.create(Node::Box, (fixed(10.0, 10.0), Layer(true))),
        ui.create(Node::Box, (fixed(10.0, 10.0), Transform(Affine::IDENTITY))),
        ui.create(
            Node::Box,
            (fixed(10.0, 10.0), MixBlend(BlendMode::from(Mix::Multiply))),
        ),
    ];
    ui.append(root, plain);
    for node in styled {
        ui.append(root, node);
    }

    let mut f = Fixture::default();
    f.build(&ui, root);
    let sources = f.sources(&ui, 1.0);

    assert!(!sources.opens_fragment(FragmentRef::Box(f.box_of(plain))));
    assert!(!sources.opens_contents(FragmentRef::Box(f.box_of(plain))));
    for node in styled {
        assert!(sources.opens_fragment(FragmentRef::Box(f.box_of(node))));
    }
}

#[test]
fn fragment_chunks_place_their_source_then_transform_it_around_its_origin() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let node = ui.create(
        Node::Box,
        (
            fixed(100.0, 40.0),
            Transform(Affine::scale(2.0)),
            Opacity(1.5),
        ),
    );
    ui.append(root, node);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let properties = f.sources(&ui, 1.0).resolve(
        FragmentRef::Box(f.box_of(node)),
        PaintChunkType::Fragment,
        Vec2::new(3.0, 4.0),
    );

    // Centred on its border box by default.
    let expected = Affine::translate((3.0, 4.0))
        * Affine::translate((50.0, 20.0))
        * Affine::scale(2.0)
        * Affine::translate((-50.0, -20.0));
    assert_affine(properties.transform, expected);
    assert_affine(properties.inverse_transform.unwrap(), expected.inverse());
    // Opacity is clamped, and nothing groups at full opacity.
    assert_eq!(properties.opacity, 1.0);
    assert!(!properties.groups());
    assert_eq!(properties.clip, None);
    assert_eq!(properties.scroll, None);
}

#[test]
fn collapsing_transforms_have_no_inverse() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let node = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            Transform(Affine::scale_non_uniform(0.0, 1.0)),
        ),
    );
    ui.append(root, node);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let properties = f.sources(&ui, 1.0).resolve(
        FragmentRef::Box(f.box_of(node)),
        PaintChunkType::Fragment,
        Vec2::ZERO,
    );

    assert_eq!(properties.inverse_transform, None);
}

#[test]
fn filters_cover_the_overflow_of_their_source() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let node = ui.create(
        Node::Box,
        (
            fixed(20.0, 10.0),
            Filter(vec![FilterEffect::blur(1.0)]),
            Opacity(0.5),
        ),
    );
    ui.append(root, node);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let properties = f.sources(&ui, 1.0).resolve(
        FragmentRef::Box(f.box_of(node)),
        PaintChunkType::Fragment,
        Vec2::ZERO,
    );

    assert!(properties.groups());
    assert_eq!(properties.opacity, 0.5);
    // A blur of 1 reaches 3 out.
    assert_eq!(
        properties.filter.unwrap().expansion_rect(),
        Rect::new(-3.0, -3.0, 3.0, 3.0)
    );
}

#[test]
fn scroll_containers_clip_and_clamp_their_scroll() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroller = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            border(2.0),
            hidden(),
            ScrollLeft(100.0),
            ScrollTop(1000.0),
        ),
    );
    ui.append(root, scroller);
    for _ in 0..3 {
        let row = ui.create(Node::Box, (fixed(40.0, 20.0),));
        ui.append(scroller, row);
    }

    let mut f = Fixture::default();
    f.build(&ui, root);
    let sources = f.sources(&ui, 1.0);
    let fragment = FragmentRef::Box(f.box_of(scroller));

    assert!(sources.opens_contents(fragment));
    assert!(!sources.opens_fragment(fragment));

    let properties = sources.resolve(fragment, PaintChunkType::Contents, Vec2::new(5.0, 5.0));
    assert_affine(properties.transform, Affine::translate((5.0, 5.0)));
    assert_eq!(
        properties.clip,
        Some(BoxShape::Rect(Rect::new(0.0, 0.0, 50.0, 30.0)))
    );
    // 60 high rows overflow the 26 high padding box by 34; nothing
    // overflows horizontally.
    assert_eq!(properties.scroll, Some(Vec2::new(0.0, 34.0)));
}

#[test]
fn clipping_one_axis_reaches_far_on_the_other_without_scrolling() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let column = ui.create(
        Node::Box,
        (
            fixed(20.0, 10.0),
            bx::Overflow(LayoutPoint::new(Overflow::Clip, Overflow::Visible)),
        ),
    );
    ui.append(root, column);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let sources = f.sources(&ui, 1.0);
    let fragment = FragmentRef::Box(f.box_of(column));

    assert!(sources.opens_contents(fragment));
    let properties = sources.resolve(fragment, PaintChunkType::Contents, Vec2::ZERO);
    let clip = properties.clip.unwrap().bounding_box();

    assert_eq!((clip.x0, clip.x1), (0.0, 20.0));
    assert!(clip.y0 < -1.0e6 && clip.y1 > 1.0e6);
    assert_eq!(properties.scroll, None);
}
