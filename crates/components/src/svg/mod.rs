//! SVG images.

use comet_accesskit::reactivity::AxStyled;
use comet_content::{ContentId, style::ObjectFit};
use comet_content_svg::{SvgContent, usvg};
use comet_prelayout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_tree::node::NodeKey;

use crate::common::own_content;

/// What an [`svg`] shows.
#[derive(Debug, Clone)]
pub enum SvgSource {
    /// A content added to the tree already, such as one shared by several
    /// images.
    Content(ContentId),
    /// A parsed SVG, added to the tree as an [`SvgContent`] for as long as
    /// the image's owner lives.
    Tree(Box<usvg::Tree>),
}

impl SvgSource {
    /// Parse SVG data with the default options.
    pub fn parse(data: &[u8]) -> Result<Self, usvg::Error> {
        Ok(Self::Tree(Box::new(usvg::Tree::from_data(
            data,
            &usvg::Options::default(),
        )?)))
    }
}

impl From<ContentId> for SvgSource {
    fn from(id: ContentId) -> Self {
        Self::Content(id)
    }
}

impl From<usvg::Tree> for SvgSource {
    fn from(tree: usvg::Tree) -> Self {
        Self::Tree(Box::new(tree))
    }
}

/// A box showing the SVG of `source`, drawn as vectors, sized by the SVG
/// unless it sets its own size. The SVG is contained in the box, unless the
/// styles set another `object_fit`.
#[bon::builder(finish_fn = build)]
pub fn svg<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    #[builder(into)] source: SvgSource,
) -> NodeKey {
    let id = match source {
        SvgSource::Content(id) => id,
        SvgSource::Tree(tree) => own_content(cx, SvgContent::new(*tree)),
    };

    style(
        cx.div()
            .role(accesskit::Role::Image)
            .display_inner(bx::DisplayInner::Content(id))
            .object_fit(ObjectFit::Contain),
    )
    .append()
}
