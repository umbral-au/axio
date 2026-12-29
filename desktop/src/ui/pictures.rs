//! The pictures above the prompt, each with its size and a way to remove it.
use super::*;
use crate::pictures::Tray;

/// `height` is the row's own. A short window has no room for the pictures
/// themselves, only for what they are.
pub(super) fn row(
    tray: &Tray,
    height: gpui::Pixels,
    cx: &mut Context<Axio>,
) -> impl IntoElement + use<> {
    let count = tray.len();
    let roomy = height >= Fit::ROOMY.pictures;
    let places = tray.places().enumerate().map(|(at, picture)| {
        let place = super::row()
            .id(("picture", at))
            .role(Role::Group)
            .flex_shrink_0()
            .h_full()
            .gap(px(8.))
            .pl(px(8.))
            .rounded(px(8.))
            .bg(SURFACE_SELECTED);
        let Some(picture) = picture else {
            return place
                .aria_label(format!("Picture {} of {count}, being added", at + 1))
                .pr(px(8.))
                .child(muted("Adding picture…"));
        };
        let size = picture.size();
        let smaller = if picture.smaller {
            ", made smaller"
        } else {
            ""
        };
        let name = format!("Picture {} of {count}, {size}{smaller}", at + 1);
        place
            .aria_label(name.clone())
            .when(roomy, |s| {
                s.child(
                    gpui::img(picture.preview.clone())
                        .max_w(px(96.))
                        .h(height - px(8.))
                        .object_fit(gpui::ObjectFit::Contain),
                )
            })
            .child(
                column()
                    .child(muted(size).text_color(TEXT_PRIMARY))
                    .when(picture.smaller && roomy, |s| s.child(muted("Made smaller"))),
            )
            .child(
                button(
                    ("remove-picture", at),
                    "",
                    Icon::Close,
                    Command::RemovePicture(picture.digest.clone()),
                    cx,
                )
                .aria_label(format!("Remove {name}")),
            )
    });
    super::row()
        .id("pictures")
        .role(Role::List)
        .aria_label("Pictures with this message")
        .h(height)
        .flex_shrink_0()
        .w_full()
        .gap(px(6.))
        .overflow_x_scroll()
        .children(places.collect::<Vec<_>>())
}
