//! Raster images.

use comet_accesskit::reactivity::AxStyled;
use comet_content::{ContentId, style::ObjectFit};
use comet_content_image::ImageContent;
use comet_prelayout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_tree::node::NodeKey;
use peniko::ImageData;

use crate::common::own_content;

/// What an [`image`] shows.
#[derive(Debug, Clone)]
pub enum ImageSource {
    /// A content added to the tree already, such as one shared by several
    /// images.
    Content(ContentId),
    /// Decoded pixels, added to the tree as an [`ImageContent`] for as long
    /// as the image's owner lives.
    Data(ImageData),
}

impl From<ContentId> for ImageSource {
    fn from(id: ContentId) -> Self {
        Self::Content(id)
    }
}

impl From<ImageData> for ImageSource {
    fn from(data: ImageData) -> Self {
        Self::Data(data)
    }
}

/// A box showing the image of `source`, sized by the image unless it sets
/// its own size. The image is contained in the box, unless the styles set
/// another `object_fit`.
#[bon::builder(finish_fn = build)]
pub fn image<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    #[builder(into)] source: ImageSource,
) -> NodeKey {
    let id = match source {
        ImageSource::Content(id) => id,
        ImageSource::Data(data) => own_content(cx, ImageContent::new(data)),
    };

    style(
        cx.div()
            .role(accesskit::Role::Image)
            .display_inner(bx::DisplayInner::Content(id))
            .object_fit(ObjectFit::Contain),
    )
    .append()
}
